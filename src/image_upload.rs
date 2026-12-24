use axum::extract::multipart::Field;
use std::collections::HashSet;
use std::time::Duration;

const MAX_UPLOAD_BYTES: usize = 5 * 1024 * 1024;
const MAX_DIMENSION: u32 = 1600;

pub struct UploadedImage {
    pub relative_path: String,
}

pub async fn save_uploaded_image(
    field: Field<'_>,
    upload_dir: &str,
    subdir: &str,
) -> Result<Option<UploadedImage>, String> {
    // 画像を選ばずに送信すると、ブラウザは名前も中身も空のファイル(application/octet-stream)を送る。
    if field.file_name().unwrap_or_default().is_empty() {
        return Ok(None);
    }
    let content_type = field.content_type().map(|s| s.to_string());
    let format = match content_type.as_deref() {
        Some("image/jpeg") => image::ImageFormat::Jpeg,
        Some("image/png") => image::ImageFormat::Png,
        Some("image/webp") => image::ImageFormat::WebP,
        Some("") | None => return Ok(None),
        Some(other) => return Err(format!("対応していない画像形式です: {other}")),
    };

    let bytes = field
        .bytes()
        .await
        .map_err(|e| format!("画像の読み込みに失敗しました: {e}"))?;

    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err("画像サイズは5MB以内にしてください。".to_string());
    }

    let img = image::load_from_memory_with_format(&bytes, format)
        .map_err(|e| format!("画像を読み込めませんでした: {e}"))?;

    let resized = if img.width() > MAX_DIMENSION || img.height() > MAX_DIMENSION {
        img.resize(
            MAX_DIMENSION,
            MAX_DIMENSION,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        img
    };

    let dir_path = std::path::Path::new(upload_dir).join(subdir);
    std::fs::create_dir_all(&dir_path).map_err(|e| format!("保存先の作成に失敗しました: {e}"))?;

    let filename = format!("{}.jpg", uuid::Uuid::new_v4());
    let full_path = dir_path.join(&filename);

    resized
        .to_rgb8()
        .save_with_format(&full_path, image::ImageFormat::Jpeg)
        .map_err(|e| format!("画像の保存に失敗しました: {e}"))?;

    Ok(Some(UploadedImage {
        relative_path: format!("{subdir}/{filename}"),
    }))
}

/// どこからも使われなくなった画像を、起動時と1日ごとに消す。
/// 差し替えや削除のたびに消すのではなくまとめて調べるので、登録に失敗して残った画像も片付く。
pub async fn cleanup_daily(db: sqlx::SqlitePool, upload_dir: String) {
    let mut interval = tokio::time::interval(Duration::from_secs(24 * 60 * 60));
    loop {
        interval.tick().await;
        // 保存した直後の画像は、まだDBに書き込まれていないことがある。
        match remove_unused(&db, &upload_dir, Duration::from_secs(60 * 60)).await {
            Ok(count) => tracing::info!("removed {count} unused images"),
            Err(e) => tracing::error!("cleaning up images failed: {e}"),
        }
    }
}

/// 使われていない画像を消して、その数を返す。このアプリが付けた名前(UUID)のファイルだけを対象にする。
pub async fn remove_unused(
    db: &sqlx::SqlitePool,
    upload_dir: &str,
    min_age: Duration,
) -> Result<usize, sqlx::Error> {
    let mut candidates = Vec::new();
    for subdir in ["brands", "flavors", "avatars"] {
        let Ok(entries) = std::fs::read_dir(std::path::Path::new(upload_dir).join(subdir)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let ours = path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok());
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age >= min_age));
            if ours && old {
                let relative = format!("{subdir}/{}", entry.file_name().to_string_lossy());
                candidates.push((relative, path));
            }
        }
    }
    let used: HashSet<String> = sqlx::query_as::<_, (String,)>(
        "SELECT logo_image_path FROM brands WHERE logo_image_path IS NOT NULL
         UNION SELECT box_image_path FROM flavors WHERE box_image_path IS NOT NULL
         UNION SELECT avatar_image_path FROM users WHERE avatar_image_path IS NOT NULL",
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|(path,)| path)
    .collect();

    let mut removed = 0;
    for (relative, path) in candidates {
        if !used.contains(&relative) {
            match std::fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(e) => tracing::warn!("removing {relative} failed: {e}"),
            }
        }
    }
    Ok(removed)
}
