use crate::auth::CurrentUser;
use crate::state::AppState;
use askama::Template;
use askama_axum::IntoResponse;
use axum::extract::State;
use axum::response::Redirect;
use axum::routing::get;
use axum::Router;

pub fn router() -> Router<AppState> {
    Router::new().route("/admin", get(dashboard))
}

#[derive(Template)]
#[template(path = "admin_dashboard.html")]
struct AdminDashboardTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    user_count: i64,
    brand_count: i64,
    flavor_count: i64,
    mix_count: i64,
}

async fn dashboard(current_user: CurrentUser, State(state): State<AppState>) -> impl IntoResponse {
    if !current_user.is_admin {
        return Redirect::to("/").into_response();
    }

    let user_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&state.db)
        .await
        .unwrap_or((0,));
    let brand_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM brands")
        .fetch_one(&state.db)
        .await
        .unwrap_or((0,));
    let flavor_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM flavors")
        .fetch_one(&state.db)
        .await
        .unwrap_or((0,));
    let mix_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM mixes")
        .fetch_one(&state.db)
        .await
        .unwrap_or((0,));

    AdminDashboardTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        user_count: user_count.0,
        brand_count: brand_count.0,
        flavor_count: flavor_count.0,
        mix_count: mix_count.0,
    }
    .into_response()
}
