use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;

pub fn router() -> Router<AppState> {
    Router::new().route("/uploads/{*path}", get(own))
}

/// ログイン中の人には、自分のアイコンと、編集できる台帳の画像だけを返す。
async fn own(
    user: Option<CurrentUser>,
    State(state): State<AppState>,
    Path(path): Path<String>,
) -> Result<Response, AppError> {
    let Some(user) = user else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let (allowed,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND avatar_image_path = ?2)
             OR EXISTS (
                SELECT 1 FROM ledgers l
                WHERE l.id IN (SELECT ledger_id FROM brands WHERE logo_image_path = ?2
                               UNION ALL SELECT ledger_id FROM flavors WHERE box_image_path = ?2
                               UNION ALL SELECT ledger_id FROM mixes WHERE image_path = ?2)
                  AND (l.owner_user_id = ?1 OR EXISTS (
                        SELECT 1 FROM ledger_members m WHERE m.ledger_id = l.id AND m.user_id = ?1)))",
    )
    .bind(user.id)
    .bind(&path)
    .fetch_one(&state.db)
    .await?;
    Ok(serve(&state, &path, allowed).await)
}

/// 共有URLからは、その持ち主の画像だけを返す。共有を止めると画像も見られなくなる。
pub(super) async fn shared(
    State(state): State<AppState>,
    Path((token, path)): Path<(String, String)>,
) -> Result<Response, AppError> {
    let (allowed,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (
            SELECT 1 FROM users u WHERE u.share_token = ?1 AND (
                u.avatar_image_path = ?2
                OR EXISTS (SELECT 1 FROM brands WHERE logo_image_path = ?2 AND owner_user_id = u.id)
                OR EXISTS (SELECT 1 FROM flavors WHERE box_image_path = ?2 AND owner_user_id = u.id)
                OR EXISTS (SELECT 1 FROM mixes WHERE image_path = ?2 AND owner_user_id = u.id AND is_public = 1)))",
    )
    .bind(&token)
    .bind(&path)
    .fetch_one(&state.db)
    .await?;
    Ok(serve(&state, &path, allowed).await)
}

/// `allowed`は「DBに保存されたパスと完全に一致した」ことも意味するので、`..`などは通らない。
async fn serve(state: &AppState, path: &str, allowed: bool) -> Response {
    if !allowed {
        return StatusCode::NOT_FOUND.into_response();
    }
    let content_type = match path.rsplit('.').next() {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        _ => "image/jpeg",
    };
    match tokio::fs::read(std::path::Path::new(&state.upload_dir).join(path)).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, content_type),
                // 画像を変えるとファイル名も変わるので、端末には保存してよい。
                (header::CACHE_CONTROL, "private, max-age=604800"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
