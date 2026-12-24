use crate::access::Viewer;
use crate::error::{is_unique_violation, AppError};
use crate::ledger::LedgerOption;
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
        .route("/taste-categories", get(list).post(create))
        .route("/taste-categories/{id}/rename", post(rename))
        .route("/taste-categories/{id}/delete", post(delete))
}

#[derive(sqlx::FromRow)]
struct TasteCategoryRow {
    id: i64,
    name: String,
    flavor_count: i64,
}

#[derive(Template, WebTemplate)]
#[template(path = "taste_categories.html")]
struct TasteCategoriesTemplate {
    viewer: Viewer,
    ledgers: Vec<LedgerOption>,
    ledger_switch_redirect: &'static str,
    error: Option<&'static str>,
    categories: Vec<TasteCategoryRow>,
}

async fn render(
    viewer: Viewer,
    state: &AppState,
    error: Option<&'static str>,
) -> Result<Response, AppError> {
    let categories = sqlx::query_as(
        "SELECT id, name,
                (SELECT COUNT(*) FROM flavor_taste_categories WHERE taste_category_id = t.id) AS flavor_count
         FROM taste_categories t WHERE ledger_id = ? ORDER BY sort_order, id",
    )
    .bind(viewer.ledger.id)
    .fetch_all(&state.db)
    .await?;
    Ok(TasteCategoriesTemplate {
        ledgers: viewer.ledgers(state).await?,
        ledger_switch_redirect: "/taste-categories",
        viewer,
        error,
        categories,
    }
    .into_response())
}

pub(super) async fn list(
    viewer: Viewer,
    State(state): State<AppState>,
) -> Result<Response, AppError> {
    render(viewer, &state, None).await
}

#[derive(Deserialize)]
pub struct CategoryNameForm {
    name: String,
}

const EMPTY_NAME: &str = "系統名を入力してください。";
const SAME_NAME: &str = "同名の系統が既に登録されています。";

async fn create(
    viewer: Viewer,
    State(state): State<AppState>,
    Form(form): Form<CategoryNameForm>,
) -> Result<Response, AppError> {
    let name = form.name.trim();
    if name.is_empty() {
        return render(viewer, &state, Some(EMPTY_NAME)).await;
    }
    let result = sqlx::query(
        "INSERT INTO taste_categories (ledger_id, name, sort_order)
         SELECT ?1, ?2, COALESCE(MAX(sort_order), -1) + 1 FROM taste_categories WHERE ledger_id = ?1",
    )
    .bind(viewer.ledger.id)
    .bind(name)
    .execute(&state.db)
    .await;
    match result {
        Err(e) if is_unique_violation(&e) => render(viewer, &state, Some(SAME_NAME)).await,
        result => {
            result?;
            Ok(Redirect::to("/taste-categories").into_response())
        }
    }
}

const FIND_LEDGER: &str = "SELECT ledger_id FROM taste_categories WHERE id = ?";

async fn rename(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<CategoryNameForm>,
) -> Result<Response, AppError> {
    let name = form.name.trim();
    if name.is_empty() {
        return render(viewer, &state, Some(EMPTY_NAME)).await;
    }
    if viewer.enter_item(&state, FIND_LEDGER, id).await? {
        let result = sqlx::query("UPDATE taste_categories SET name = ? WHERE id = ?")
            .bind(name)
            .bind(id)
            .execute(&state.db)
            .await;
        match result {
            Err(e) if is_unique_violation(&e) => {
                return render(viewer, &state, Some(SAME_NAME)).await
            }
            result => result?,
        };
    }
    Ok(Redirect::to("/taste-categories").into_response())
}

async fn delete(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if viewer.enter_item(&state, FIND_LEDGER, id).await? {
        let mut tx = state.db.begin().await?;
        sqlx::query("DELETE FROM flavor_taste_categories WHERE taste_category_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM taste_categories WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    Ok(Redirect::to("/taste-categories").into_response())
}
