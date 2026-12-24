mod access;
mod auth;
mod brand_templates;
pub mod db;
mod error;
mod google;
mod image_upload;
mod ledger;
mod login_limit;
mod models;
mod pricing;
mod routes;
mod state;
mod taste_category;
#[cfg(test)]
mod tests;

use axum::extract::DefaultBodyLimit;
use axum::Router;
use std::net::SocketAddr;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;
use tower_sessions::cookie::SameSite;
use tower_sessions::{Expiry, SessionManagerLayer};
use tower_sessions_sqlx_store::SqliteStore;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt::init();

    let pool = db::init_pool().await.expect("failed to init db pool");

    let upload_dir = std::env::var("UPLOAD_DIR").unwrap_or_else(|_| "data/uploads".to_string());
    std::fs::create_dir_all(&upload_dir).expect("failed to create upload dir");

    tokio::spawn(image_upload::cleanup_daily(
        pool.clone(),
        upload_dir.clone(),
    ));

    let cookie_secure = std::env::var("COOKIE_SECURE")
        .map(|v| v == "true")
        .unwrap_or(false);
    let app = build_app(
        pool,
        upload_dir,
        cookie_secure,
        google::GoogleConfig::from_env(),
    )
    .await;

    let addr: SocketAddr = std::env::var("BIND_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:3000".to_string())
        .parse()
        .expect("invalid BIND_ADDR");

    tracing::info!("listening on {addr}");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn build_app(
    pool: sqlx::SqlitePool,
    upload_dir: String,
    cookie_secure: bool,
    google: Option<google::GoogleConfig>,
) -> Router {
    brand_templates::fill_missing_logos(&pool, &upload_dir).await;
    brand_templates::refresh_descriptions(&pool).await;

    let state = state::AppState {
        db: pool.clone(),
        upload_dir,
        login_limiter: Default::default(),
        register_limiter: Default::default(),
        google,
    };

    let session_store = SqliteStore::new(pool);
    session_store
        .migrate()
        .await
        .expect("failed to run session store migration");

    let session_layer = SessionManagerLayer::new(session_store)
        .with_secure(cookie_secure)
        // 共有URLをLINE等の外部アプリから開いたときもログイン状態を維持する。
        // LaxでもクロスサイトのPOSTにはCookieが付かない。
        .with_same_site(SameSite::Lax)
        .with_expiry(Expiry::OnInactivity(time::Duration::days(30)));

    // 更新後に古いJSやCSSが使われ続けないよう、使う前に必ず更新を確認させる。
    let static_files = Router::new()
        .fallback_service(ServeDir::new("static"))
        .layer(SetResponseHeaderLayer::overriding(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-cache"),
        ));

    Router::new()
        .merge(routes::health::router())
        .merge(routes::home::router())
        .merge(routes::auth::router())
        .merge(routes::google::router())
        .merge(routes::brands::router())
        .merge(routes::flavors::router())
        .merge(routes::mix_groups::router())
        .merge(routes::mixes::router())
        .merge(routes::users::router())
        .merge(routes::admin::router())
        .merge(routes::inventory::router())
        .merge(routes::ledgers::router())
        .merge(routes::taste_categories::router())
        .merge(routes::stats::router())
        .merge(routes::uploads::router())
        .merge(routes::shared::router())
        .nest("/static", static_files)
        // 画像は5MBまで許可する（axumの既定は2MB）。フォームの他項目の分だけ余裕を持たせる。
        .layer(DefaultBodyLimit::max(6 * 1024 * 1024))
        .with_state(state)
        .layer(session_layer)
        .layer(TraceLayer::new_for_http())
}
