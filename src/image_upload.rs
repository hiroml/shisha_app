use axum::extract::multipart::Field;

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
