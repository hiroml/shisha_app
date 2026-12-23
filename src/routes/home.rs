use crate::auth::CurrentUser;
use crate::state::AppState;
use askama::Template;
use askama_axum::IntoResponse;
use axum::{routing::get, Router};

#[derive(Template)]
#[template(path = "home.html")]
struct HomeTemplate {
    display_name: String,
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(home))
}

async fn home(current_user: CurrentUser) -> impl IntoResponse {
    HomeTemplate {
        display_name: current_user.display_name,
    }
}
