use crate::auth::CurrentUser;
use crate::ledger;
use crate::models::remaining_band;
use crate::state::AppState;
use askama::Template;
use askama_axum::IntoResponse;
use axum::extract::{Path, State};
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use tower_sessions::Session;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/posts", post(create_post))
        .route("/posts/:id/delete", post(delete_post))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct RecentActivityRow {
    id: i64,
    name: String,
    updated_at: String,
    remaining_percent: f64,
}

impl RecentActivityRow {
    fn remaining_percent_rounded(&self) -> i64 {
        self.remaining_percent.round() as i64
    }

    fn remaining_band(&self) -> &'static str {
        remaining_band(self.remaining_percent)
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct RecommendedFlavorRow {
    id: i64,
    name: String,
    box_image_path: Option<String>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct TopFlavorRow {
    id: i64,
    name: String,
    brand_name: String,
    avg_rating: f64,
    rating_count: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct TopMixRow {
    id: i64,
    name: String,
    avg_rating: f64,
    rating_count: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct PostRow {
    id: i64,
    user_id: i64,
    display_name: String,
    body: String,
    created_at: String,
}

struct PostView {
    id: i64,
    display_name: String,
    body: String,
    created_at: String,
    is_mine: bool,
}

#[derive(Template)]
#[template(path = "home.html")]
struct HomeTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    ledger_name: String,
    brand_count: i64,
    flavor_count: i64,
    mix_count: i64,
    low_stock_count: i64,
    recent_activity: Vec<RecentActivityRow>,
    recommended_flavors: Vec<RecommendedFlavorRow>,
    top_flavors: Vec<TopFlavorRow>,
    top_mixes: Vec<TopMixRow>,
    posts: Vec<PostView>,
}

async fn home(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
) -> impl IntoResponse {
    let ledger_id = ledger::active_ledger_id(&session, &state, current_user.id).await;
    let ledger_name = sqlx::query_as::<_, (String,)>("SELECT name FROM ledgers WHERE id = ?")
        .bind(ledger_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .map(|(n,)| n)
        .unwrap_or_default();

    let brand_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM brands WHERE ledger_id = ?")
        .bind(ledger_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or((0,));
    let flavor_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM flavors WHERE ledger_id = ?")
        .bind(ledger_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or((0,));
    let mix_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM mixes WHERE ledger_id = ?")
        .bind(ledger_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or((0,));
    let low_stock_count: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM flavors WHERE ledger_id = ? AND remaining_percent < 20",
    )
    .bind(ledger_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or((0,));

    let recent_activity = sqlx::query_as::<_, RecentActivityRow>(
        "SELECT id, name, updated_at, remaining_percent FROM flavors
         WHERE ledger_id = ? ORDER BY updated_at DESC LIMIT 6",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let recommended_flavors = sqlx::query_as::<_, RecommendedFlavorRow>(
        "SELECT f.id, f.name, f.box_image_path FROM flavors f
         WHERE f.ledger_id = ?
           AND NOT EXISTS (SELECT 1 FROM flavor_ratings fr WHERE fr.flavor_id = f.id AND fr.user_id = ?)
         ORDER BY f.created_at DESC LIMIT 5",
    )
    .bind(ledger_id)
    .bind(current_user.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let top_flavors = sqlx::query_as::<_, TopFlavorRow>(
        "SELECT f.id, f.name, b.name AS brand_name, AVG(fr.rating) AS avg_rating, COUNT(fr.rating) AS rating_count
         FROM flavors f
         JOIN flavor_ratings fr ON fr.flavor_id = f.id
         JOIN brands b ON b.id = f.brand_id
         GROUP BY f.id
         ORDER BY avg_rating DESC, rating_count DESC
         LIMIT 5",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let top_mixes = sqlx::query_as::<_, TopMixRow>(
        "SELECT m.id, m.name, AVG(mr.rating) AS avg_rating, COUNT(mr.rating) AS rating_count
         FROM mixes m
         JOIN mix_ratings mr ON mr.mix_id = m.id
         WHERE m.is_public = 1
         GROUP BY m.id
         ORDER BY avg_rating DESC, rating_count DESC
         LIMIT 5",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let posts = sqlx::query_as::<_, PostRow>(
        "SELECT p.id, p.user_id, u.display_name, p.body, p.created_at
         FROM posts p JOIN users u ON u.id = p.user_id
         ORDER BY p.created_at DESC LIMIT 20",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|p| PostView {
        id: p.id,
        display_name: p.display_name,
        body: p.body,
        created_at: p.created_at,
        is_mine: p.user_id == current_user.id,
    })
    .collect();

    HomeTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        ledger_name,
        brand_count: brand_count.0,
        flavor_count: flavor_count.0,
        mix_count: mix_count.0,
        low_stock_count: low_stock_count.0,
        recent_activity,
        recommended_flavors,
        top_flavors,
        top_mixes,
        posts,
    }
}

#[derive(Deserialize)]
pub struct CreatePostForm {
    body: String,
}

async fn create_post(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Form(form): Form<CreatePostForm>,
) -> impl IntoResponse {
    let body = form.body.trim().to_string();
    if !body.is_empty() {
        let _ = sqlx::query("INSERT INTO posts (user_id, body) VALUES (?, ?)")
            .bind(current_user.id)
            .bind(&body)
            .execute(&state.db)
            .await;
    }
    Redirect::to("/")
}

async fn delete_post(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let _ = sqlx::query("DELETE FROM posts WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(current_user.id)
        .execute(&state.db)
        .await;
    Redirect::to("/")
}
