use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::pricing::{price_row, template_prices, PriceRow};
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/admin", get(dashboard))
        .route("/admin/changelog", post(create_changelog))
        .route("/admin/changelog/{id}/delete", post(delete_changelog))
        .route("/admin/requests/{id}/toggle", post(toggle_request))
        .route("/admin/users/{id}/grant", post(grant_admin))
        .route("/admin/users/{id}/revoke", post(revoke_admin))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct ChangelogRow {
    id: i64,
    title: String,
    created_on: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct RequestRow {
    id: i64,
    display_name: String,
    body: String,
    is_done: bool,
    created_on: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin_dashboard.html")]
struct AdminDashboardTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    user_count: i64,
    brand_count: i64,
    flavor_count: i64,
    mix_count: i64,
    /// 有名ブランドの定価（アプリの既定値）。
    price_rows: Vec<PriceRow>,
    changelog: Vec<ChangelogRow>,
    requests: Vec<RequestRow>,
}

async fn dashboard(
    current_user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Response, AppError> {
    if !current_user.is_admin {
        return Ok(Redirect::to("/").into_response());
    }

    let user_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&state.db)
        .await?;
    let brand_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM brands")
        .fetch_one(&state.db)
        .await?;
    let flavor_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM flavors")
        .fetch_one(&state.db)
        .await?;
    let mix_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM mixes")
        .fetch_one(&state.db)
        .await?;

    let changelog = sqlx::query_as::<_, ChangelogRow>(
        "SELECT id, title, date(created_at, '+9 hours') AS created_on
         FROM changelog_entries ORDER BY id DESC",
    )
    .fetch_all(&state.db)
    .await?;
    let requests = sqlx::query_as::<_, RequestRow>(
        "SELECT r.id, u.display_name, r.body, r.is_done, date(r.created_at, '+9 hours') AS created_on
         FROM feature_requests r JOIN users u ON u.id = r.user_id
         ORDER BY r.is_done, r.id DESC LIMIT 200",
    )
    .fetch_all(&state.db)
    .await?;

    Ok(AdminDashboardTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        user_count: user_count.0,
        brand_count: brand_count.0,
        flavor_count: flavor_count.0,
        mix_count: mix_count.0,
        price_rows: crate::brand_templates::BRAND_TEMPLATES
            .iter()
            .filter_map(|t| price_row(t.name, &template_prices(t.name)))
            .collect(),
        changelog,
        requests,
    }
    .into_response())
}

#[derive(Deserialize)]
struct ChangelogForm {
    title: String,
    #[serde(default)]
    body: String,
}

async fn create_changelog(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Form(form): Form<ChangelogForm>,
) -> Result<Response, AppError> {
    if !current_user.is_admin {
        return Ok(Redirect::to("/").into_response());
    }
    let title = form.title.trim();
    if !title.is_empty() {
        sqlx::query("INSERT INTO changelog_entries (title, body) VALUES (?, ?)")
            .bind(title)
            .bind(form.body.trim())
            .execute(&state.db)
            .await?;
    }
    Ok(Redirect::to("/admin").into_response())
}

async fn delete_changelog(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if !current_user.is_admin {
        return Ok(Redirect::to("/").into_response());
    }
    sqlx::query("DELETE FROM changelog_entries WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Redirect::to("/admin").into_response())
}

async fn toggle_request(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if !current_user.is_admin {
        return Ok(Redirect::to("/").into_response());
    }
    sqlx::query("UPDATE feature_requests SET is_done = 1 - is_done WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Redirect::to("/admin").into_response())
}

async fn grant_admin(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if !current_user.is_admin {
        return Ok(Redirect::to("/").into_response());
    }
    sqlx::query("UPDATE users SET is_admin = 1 WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Redirect::to("/users").into_response())
}

/// 管理者が誰もいなくならないよう、最後の1人からは外さない。
async fn revoke_admin(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if !current_user.is_admin {
        return Ok(Redirect::to("/").into_response());
    }
    sqlx::query(
        "UPDATE users SET is_admin = 0
         WHERE id = ? AND (SELECT COUNT(*) FROM users WHERE is_admin = 1) > 1",
    )
    .bind(id)
    .execute(&state.db)
    .await?;
    Ok(Redirect::to("/users").into_response())
}
