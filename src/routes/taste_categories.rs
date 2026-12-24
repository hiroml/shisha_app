use crate::auth::CurrentUser;
use crate::ledger;
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use tower_sessions::Session;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/taste-categories", get(list).post(create))
        .route("/taste-categories/{id}/rename", post(rename))
        .route("/taste-categories/{id}/delete", post(delete))
}

struct TasteCategoryRow {
    id: i64,
    name: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "taste_categories.html")]
struct TasteCategoriesTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    error: Option<String>,
    ledger_name: String,
    categories: Vec<TasteCategoryRow>,
}

async fn render(
    current_user: &CurrentUser,
    state: &AppState,
    session: &Session,
    error: Option<String>,
) -> TasteCategoriesTemplate {
    let ledger_id = ledger::active_ledger_id(session, state, current_user.id).await;
    let ledger_name = sqlx::query_as::<_, (String,)>("SELECT name FROM ledgers WHERE id = ?")
        .bind(ledger_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .map(|(n,)| n)
        .unwrap_or_default();

    let categories = crate::taste_category::list_for_ledger(state, ledger_id)
        .await
        .into_iter()
        .map(|c| TasteCategoryRow {
            id: c.id,
            name: c.name,
        })
        .collect();

    TasteCategoriesTemplate {
        display_name: current_user.display_name.clone(),
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        current_user_is_admin: current_user.is_admin,
        error,
        ledger_name,
        categories,
    }
}

async fn list(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
) -> impl IntoResponse {
    render(&current_user, &state, &session, None).await
}

#[derive(Deserialize)]
pub struct CreateCategoryForm {
    name: String,
}

async fn create(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Form(form): Form<CreateCategoryForm>,
) -> impl IntoResponse {
    let name = form.name.trim().to_string();
    if name.is_empty() {
        return render(
            &current_user,
            &state,
            &session,
            Some("系統名を入力してください。".to_string()),
        )
        .await
        .into_response();
    }

    let ledger_id = ledger::active_ledger_id(&session, &state, current_user.id).await;
    let next_sort: (i64,) = sqlx::query_as(
        "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM taste_categories WHERE ledger_id = ?",
    )
    .bind(ledger_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or((0,));

    let result =
        sqlx::query("INSERT INTO taste_categories (ledger_id, name, sort_order) VALUES (?, ?, ?)")
            .bind(ledger_id)
            .bind(&name)
            .bind(next_sort.0)
            .execute(&state.db)
            .await;

    match result {
        Ok(_) => Redirect::to("/taste-categories").into_response(),
        Err(_) => render(
            &current_user,
            &state,
            &session,
            Some("同名の系統が既に登録されています。".to_string()),
        )
        .await
        .into_response(),
    }
}

#[derive(Deserialize)]
pub struct RenameCategoryForm {
    name: String,
}

async fn rename(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    Form(form): Form<RenameCategoryForm>,
) -> impl IntoResponse {
    let ledger_id = ledger::active_ledger_id(&session, &state, current_user.id).await;
    let name = form.name.trim().to_string();
    if !name.is_empty() {
        let _ = sqlx::query("UPDATE taste_categories SET name = ? WHERE id = ? AND ledger_id = ?")
            .bind(&name)
            .bind(id)
            .bind(ledger_id)
            .execute(&state.db)
            .await;
    }
    Redirect::to("/taste-categories")
}

async fn delete(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let ledger_id = ledger::active_ledger_id(&session, &state, current_user.id).await;
    let owned = sqlx::query_as::<_, (i64,)>(
        "SELECT id FROM taste_categories WHERE id = ? AND ledger_id = ?",
    )
    .bind(id)
    .bind(ledger_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    if owned.is_some() {
        let _ = sqlx::query("DELETE FROM flavor_taste_categories WHERE taste_category_id = ?")
            .bind(id)
            .execute(&state.db)
            .await;
        let _ = sqlx::query("DELETE FROM taste_categories WHERE id = ? AND ledger_id = ?")
            .bind(id)
            .bind(ledger_id)
            .execute(&state.db)
            .await;
    }
    Redirect::to("/taste-categories")
}
