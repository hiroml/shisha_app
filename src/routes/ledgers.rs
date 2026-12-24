use crate::auth::CurrentUser;
use crate::ledger::{self, Ledger, SESSION_LEDGER_KEY};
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
        .route("/ledgers", get(list).post(create))
        .route("/ledgers/{id}/switch", post(switch))
        .route("/ledgers/{id}/rename", post(rename))
        .route("/ledgers/{id}/delete", post(delete))
}

struct LedgerRow {
    id: i64,
    name: String,
    active: bool,
    brand_count: i64,
    flavor_count: i64,
    mix_count: i64,
}

#[derive(Template, WebTemplate)]
#[template(path = "ledgers.html")]
struct LedgersTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    error: Option<String>,
    ledgers: Vec<LedgerRow>,
}

async fn list(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
) -> impl IntoResponse {
    render(&current_user, &state, &session, None).await
}

async fn render(
    current_user: &CurrentUser,
    state: &AppState,
    session: &Session,
    error: Option<String>,
) -> LedgersTemplate {
    let active_id = ledger::active_ledger_id(session, state, current_user.id).await;
    let ledgers = ledger::list_ledgers(state, current_user.id).await;

    let mut rows = Vec::with_capacity(ledgers.len());
    for l in ledgers {
        let brand_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM brands WHERE ledger_id = ?")
            .bind(l.id)
            .fetch_one(&state.db)
            .await
            .unwrap_or((0,));
        let flavor_count: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM flavors WHERE ledger_id = ?")
                .bind(l.id)
                .fetch_one(&state.db)
                .await
                .unwrap_or((0,));
        let mix_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM mixes WHERE ledger_id = ?")
            .bind(l.id)
            .fetch_one(&state.db)
            .await
            .unwrap_or((0,));
        rows.push(LedgerRow {
            id: l.id,
            name: l.name,
            active: l.id == active_id,
            brand_count: brand_count.0,
            flavor_count: flavor_count.0,
            mix_count: mix_count.0,
        });
    }

    LedgersTemplate {
        display_name: current_user.display_name.clone(),
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        current_user_is_admin: current_user.is_admin,
        error,
        ledgers: rows,
    }
}

#[derive(Deserialize)]
pub struct CreateLedgerForm {
    name: String,
}

async fn create(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Form(form): Form<CreateLedgerForm>,
) -> impl IntoResponse {
    let name = form.name.trim().to_string();
    if name.is_empty() {
        return render(
            &current_user,
            &state,
            &session,
            Some("台帳名を入力してください。".to_string()),
        )
        .await
        .into_response();
    }

    let result = sqlx::query("INSERT INTO ledgers (owner_user_id, name) VALUES (?, ?)")
        .bind(current_user.id)
        .bind(&name)
        .execute(&state.db)
        .await;

    match result {
        Ok(res) => {
            crate::taste_category::seed_defaults(&state, res.last_insert_rowid()).await;
            Redirect::to("/ledgers").into_response()
        }
        Err(_) => render(
            &current_user,
            &state,
            &session,
            Some("台帳の作成に失敗しました。".to_string()),
        )
        .await
        .into_response(),
    }
}

#[derive(Deserialize)]
pub struct SwitchLedgerForm {
    redirect_to: Option<String>,
}

async fn switch(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    Form(form): Form<SwitchLedgerForm>,
) -> impl IntoResponse {
    let owned =
        sqlx::query_as::<_, (i64,)>("SELECT id FROM ledgers WHERE id = ? AND owner_user_id = ?")
            .bind(id)
            .bind(current_user.id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    if owned.is_some() {
        let _ = session.insert(SESSION_LEDGER_KEY, id).await;
    }
    let target = form
        .redirect_to
        .filter(|p| p.starts_with('/') && !p.starts_with("//"))
        .unwrap_or_else(|| "/ledgers".to_string());
    Redirect::to(&target)
}

#[derive(Deserialize)]
pub struct RenameLedgerForm {
    name: String,
}

async fn rename(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<RenameLedgerForm>,
) -> impl IntoResponse {
    let name = form.name.trim().to_string();
    if !name.is_empty() {
        let _ = sqlx::query(
            "UPDATE ledgers SET name = ?, updated_at = datetime('now') WHERE id = ? AND owner_user_id = ?",
        )
        .bind(&name)
        .bind(id)
        .bind(current_user.id)
        .execute(&state.db)
        .await;
    }
    Redirect::to("/ledgers")
}

async fn delete(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let ledger = sqlx::query_as::<_, Ledger>(
        "SELECT id, owner_user_id, name FROM ledgers WHERE id = ? AND owner_user_id = ?",
    )
    .bind(id)
    .bind(current_user.id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some(_ledger) = ledger else {
        return Redirect::to("/ledgers").into_response();
    };

    let ledger_count: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM ledgers WHERE owner_user_id = ?")
            .bind(current_user.id)
            .fetch_one(&state.db)
            .await
            .unwrap_or((1,));
    if ledger_count.0 <= 1 {
        return render(
            &current_user,
            &state,
            &session,
            Some("最後の台帳は削除できません。".to_string()),
        )
        .await
        .into_response();
    }

    let item_count: (i64,) = sqlx::query_as(
        "SELECT
            (SELECT COUNT(*) FROM brands WHERE ledger_id = ?) +
            (SELECT COUNT(*) FROM flavors WHERE ledger_id = ?) +
            (SELECT COUNT(*) FROM mixes WHERE ledger_id = ?)",
    )
    .bind(id)
    .bind(id)
    .bind(id)
    .fetch_one(&state.db)
    .await
    .unwrap_or((1,));
    if item_count.0 > 0 {
        return render(
            &current_user,
            &state,
            &session,
            Some(
                "この台帳にはブランド・フレーバー・ミックスが残っているため削除できません。"
                    .to_string(),
            ),
        )
        .await
        .into_response();
    }

    let _ = sqlx::query(
        "DELETE FROM flavor_taste_categories WHERE taste_category_id IN (SELECT id FROM taste_categories WHERE ledger_id = ?)",
    )
    .bind(id)
    .execute(&state.db)
    .await;
    let _ = sqlx::query("DELETE FROM taste_categories WHERE ledger_id = ?")
        .bind(id)
        .execute(&state.db)
        .await;
    let _ = sqlx::query("DELETE FROM ledgers WHERE id = ? AND owner_user_id = ?")
        .bind(id)
        .bind(current_user.id)
        .execute(&state.db)
        .await;

    if let Ok(Some(active)) = session.get::<i64>(SESSION_LEDGER_KEY).await {
        if active == id {
            let _ = session.remove::<i64>(SESSION_LEDGER_KEY).await;
        }
    }

    Redirect::to("/ledgers").into_response()
}
