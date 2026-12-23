mod db;
mod routes;
mod state;

use axum::Router;
use std::net::SocketAddr;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt::init();

    let pool = db::init_pool().await.expect("failed to init db pool");
    let state = state::AppState { db: pool };

    let upload_dir = std::env::var("UPLOAD_DIR").unwrap_or_else(|_| "data/uploads".to_string());
    std::fs::create_dir_all(&upload_dir).expect("failed to create upload dir");

    let app = Router::new()
        .merge(routes::health::router())
        .merge(routes::home::router())
        .nest_service("/static", ServeDir::new("static"))
        .nest_service("/uploads", ServeDir::new(upload_dir))
        .with_state(state)
        .layer(TraceLayer::new_for_http());

    let addr: SocketAddr = std::env::var("BIND_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:3000".to_string())
        .parse()
        .expect("invalid BIND_ADDR");

    tracing::info!("listening on {addr}");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
