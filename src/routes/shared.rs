//! 共有URL(`/u/{token}`)以下の画面。自分の台帳と同じハンドラを、閲覧専用で使う。
//! 書き込めるのは、ログイン中の人の評価とコメントだけ。
use super::{brands, flavors, inventory, mixes, stats, taste_categories, uploads, users};
use crate::state::AppState;
use axum::http::{HeaderName, HeaderValue};
use axum::routing::{get, post};
use axum::Router;
use tower_http::set_header::SetResponseHeaderLayer;

pub fn router() -> Router<AppState> {
    let pages = Router::new()
        .route("/", get(users::shared))
        .route("/brands", get(brands::list))
        .route("/brands/{id}", get(brands::show))
        .route("/flavors", get(flavors::list))
        .route("/flavors/{id}", get(flavors::show))
        .route("/flavors/{id}/rating", post(flavors::update_rating))
        .route("/mixes", get(mixes::list))
        .route("/mixes/{id}", get(mixes::show))
        .route("/mixes/{id}/rating", post(mixes::update_rating))
        .route("/mixes/{id}/comments", post(mixes::create_comment))
        .route(
            "/mixes/{id}/comments/{comment_id}/delete",
            post(mixes::delete_comment),
        )
        .route("/inventory", get(inventory::show))
        .route("/taste-categories", get(taste_categories::list))
        .route("/stats", get(stats::show))
        .route("/uploads/{*path}", get(uploads::shared))
        // 検索エンジンに載せない。
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("x-robots-tag"),
            HeaderValue::from_static("noindex"),
        ));
    Router::new().nest("/u/{token}", pages)
}
