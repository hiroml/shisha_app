use crate::state::AppState;
use askama::Template;
use askama_axum::IntoResponse;
use axum::{routing::get, Router};

#[derive(Template)]
#[template(path = "home.html")]
struct HomeTemplate {
    title: &'static str,
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(home))
}

async fn home() -> impl IntoResponse {
    HomeTemplate {
        title: "Shisha Cellar",
    }
}
