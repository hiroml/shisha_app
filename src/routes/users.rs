use crate::auth::CurrentUser;
use crate::state::AppState;
use askama::Template;
use askama_axum::IntoResponse;
use axum::extract::{Path, State};
use axum::response::Redirect;
use axum::routing::get;
use axum::Router;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users", get(list))
        .route("/users/:id", get(show))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct UserRow {
    id: i64,
    display_name: String,
}

#[derive(Template)]
#[template(path = "users_list.html")]
struct UsersListTemplate {
    display_name: String,
    current_user_id: i64,
    users: Vec<UserRow>,
}

async fn list(current_user: CurrentUser, State(state): State<AppState>) -> impl IntoResponse {
    let users =
        sqlx::query_as::<_, UserRow>("SELECT id, display_name FROM users ORDER BY display_name")
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();

    UsersListTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        users,
    }
}

#[derive(Template)]
#[template(path = "user_show.html")]
struct UserShowTemplate {
    display_name: String,
    profile_user_id: i64,
    profile_display_name: String,
    is_self: bool,
}

async fn show(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let user = sqlx::query_as::<_, UserRow>("SELECT id, display_name FROM users WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();

    let Some(user) = user else {
        return Redirect::to("/users").into_response();
    };

    UserShowTemplate {
        display_name: current_user.display_name,
        profile_user_id: user.id,
        profile_display_name: user.display_name,
        is_self: user.id == current_user.id,
    }
    .into_response()
}
