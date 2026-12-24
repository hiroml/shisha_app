use crate::auth::{CurrentUser, SESSION_AFTER_LOGIN_KEY};
use crate::error::{not_found, AppError};
use crate::ledger::{self, SESSION_LEDGER_KEY};
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Redirect, Response};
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
        .route("/ledgers/{id}/invite", post(issue_invite))
        .route("/ledgers/{id}/invite/stop", post(stop_invite))
        .route(
            "/ledgers/{id}/members/{user_id}/remove",
            post(remove_member),
        )
        .route("/ledgers/{id}/leave", post(leave))
        .route("/invite/{token}", get(invite_page).post(accept_invite))
}

#[derive(sqlx::FromRow)]
struct LedgerRow {
    id: i64,
    name: String,
    active: bool,
    /// 編集メンバーとして参加している台帳なら、持ち主の表示名。
    owner_name: Option<String>,
    invite_token: Option<String>,
    brand_count: i64,
    flavor_count: i64,
    mix_count: i64,
    #[sqlx(skip)]
    members: Vec<Member>,
}

#[derive(Default, sqlx::FromRow)]
struct Member {
    ledger_id: i64,
    user_id: i64,
    display_name: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "ledgers.html")]
struct LedgersTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    error: Option<&'static str>,
    ledgers: Vec<LedgerRow>,
}

async fn list(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
) -> Result<Response, AppError> {
    render(current_user, &state, &session, None).await
}

async fn render(
    current_user: CurrentUser,
    state: &AppState,
    session: &Session,
    error: Option<&'static str>,
) -> Result<Response, AppError> {
    let active = ledger::active_ledger(session, state, current_user.id).await?;
    let mut ledgers = sqlx::query_as::<_, LedgerRow>(
        "SELECT l.id, l.name, l.id = ?2 AS active,
                CASE WHEN l.owner_user_id <> ?1 THEN u.display_name END AS owner_name,
                CASE WHEN l.owner_user_id = ?1 THEN l.invite_token END AS invite_token,
                (SELECT COUNT(*) FROM brands WHERE ledger_id = l.id) AS brand_count,
                (SELECT COUNT(*) FROM flavors WHERE ledger_id = l.id) AS flavor_count,
                (SELECT COUNT(*) FROM mixes WHERE ledger_id = l.id) AS mix_count
         FROM ledgers l JOIN users u ON u.id = l.owner_user_id
         WHERE l.owner_user_id = ?1 OR EXISTS (
           SELECT 1 FROM ledger_members m WHERE m.ledger_id = l.id AND m.user_id = ?1)
         ORDER BY l.owner_user_id <> ?1, l.id",
    )
    .bind(current_user.id)
    .bind(active.id)
    .fetch_all(&state.db)
    .await?;
    let members = sqlx::query_as::<_, Member>(
        "SELECT m.ledger_id, m.user_id, u.display_name
         FROM ledger_members m JOIN users u ON u.id = m.user_id JOIN ledgers l ON l.id = m.ledger_id
         WHERE l.owner_user_id = ? ORDER BY m.created_at, u.display_name",
    )
    .bind(current_user.id)
    .fetch_all(&state.db)
    .await?;
    for member in members {
        if let Some(ledger) = ledgers.iter_mut().find(|l| l.id == member.ledger_id) {
            ledger.members.push(member);
        }
    }

    Ok(LedgersTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        error,
        ledgers,
    }
    .into_response())
}

#[derive(Deserialize)]
pub struct LedgerNameForm {
    name: String,
}

async fn create(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Form(form): Form<LedgerNameForm>,
) -> Result<Response, AppError> {
    let name = form.name.trim();
    if name.is_empty() {
        let error = Some("台帳名を入力してください。");
        return render(current_user, &state, &session, error).await;
    }
    ledger::create(&state, current_user.id, name).await?;
    Ok(Redirect::to("/ledgers").into_response())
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
) -> Result<Redirect, AppError> {
    let editable = ledger::find_editable(&state, current_user.id, id).await?;
    if editable.is_some() {
        let _ = session.insert(SESSION_LEDGER_KEY, id).await;
    }
    let target = form
        .redirect_to
        .filter(|p| p.starts_with('/') && !p.starts_with("//"))
        .unwrap_or_else(|| "/ledgers".to_string());
    Ok(Redirect::to(&target))
}

async fn rename(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    Form(form): Form<LedgerNameForm>,
) -> Result<Response, AppError> {
    let name = form.name.trim();
    if name.is_empty() {
        let error = Some("台帳名を入力してください。");
        return render(current_user, &state, &session, error).await;
    }
    sqlx::query(
        "UPDATE ledgers SET name = ?, updated_at = datetime('now') WHERE id = ? AND owner_user_id = ?",
    )
    .bind(name)
    .bind(id)
    .bind(current_user.id)
    .execute(&state.db)
    .await?;
    Ok(Redirect::to("/ledgers").into_response())
}

async fn delete(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    let mut tx = state.db.begin().await?;
    let (owned, total, items): (bool, i64, i64) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM ledgers WHERE id = ?1 AND owner_user_id = ?2),
                (SELECT COUNT(*) FROM ledgers WHERE owner_user_id = ?2),
                (SELECT COUNT(*) FROM brands WHERE ledger_id = ?1)
                  + (SELECT COUNT(*) FROM flavors WHERE ledger_id = ?1)
                  + (SELECT COUNT(*) FROM mixes WHERE ledger_id = ?1)",
    )
    .bind(id)
    .bind(current_user.id)
    .fetch_one(&mut *tx)
    .await?;
    if !owned {
        return Ok(Redirect::to("/ledgers").into_response());
    }
    let error = if total <= 1 {
        Some("最後の台帳は削除できません。")
    } else if items > 0 {
        Some("この台帳にはブランド・フレーバー・ミックスが残っているため削除できません。")
    } else {
        None
    };
    if error.is_some() {
        drop(tx);
        return render(current_user, &state, &session, error).await;
    }
    sqlx::query("DELETE FROM taste_categories WHERE ledger_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM ledgers WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Redirect::to("/ledgers").into_response())
}

/// 編集メンバーの招待URLを発行する。既にあれば作り直し、以前のURLは無効になる。
async fn issue_invite(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Redirect, AppError> {
    let token = uuid::Uuid::new_v4().simple().to_string();
    set_invite_token(&state, current_user.id, id, Some(token)).await
}

/// 招待URLを止める。すでに参加している人はそのまま残る。
async fn stop_invite(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Redirect, AppError> {
    set_invite_token(&state, current_user.id, id, None).await
}

async fn set_invite_token(
    state: &AppState,
    owner_id: i64,
    ledger_id: i64,
    token: Option<String>,
) -> Result<Redirect, AppError> {
    sqlx::query("UPDATE ledgers SET invite_token = ? WHERE id = ? AND owner_user_id = ?")
        .bind(token)
        .bind(ledger_id)
        .bind(owner_id)
        .execute(&state.db)
        .await?;
    Ok(Redirect::to(&format!("/ledgers#ledger-{ledger_id}")))
}

async fn remove_member(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path((id, user_id)): Path<(i64, i64)>,
) -> Result<Redirect, AppError> {
    sqlx::query(
        "DELETE FROM ledger_members WHERE ledger_id = ?1 AND user_id = ?2
           AND EXISTS (SELECT 1 FROM ledgers WHERE id = ?1 AND owner_user_id = ?3)",
    )
    .bind(id)
    .bind(user_id)
    .bind(current_user.id)
    .execute(&state.db)
    .await?;
    Ok(Redirect::to(&format!("/ledgers#ledger-{id}")))
}

async fn leave(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Redirect, AppError> {
    sqlx::query("DELETE FROM ledger_members WHERE ledger_id = ? AND user_id = ?")
        .bind(id)
        .bind(current_user.id)
        .execute(&state.db)
        .await?;
    Ok(Redirect::to("/ledgers"))
}

#[derive(Template, WebTemplate)]
#[template(path = "invite.html")]
struct InviteTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    token: String,
    ledger_name: String,
    owner_name: String,
}

const INVALID_INVITE: &str = "この招待URLは無効です。台帳の持ち主に新しいURLを確認してください。";

async fn find_invite(
    state: &AppState,
    token: &str,
) -> Result<Option<(i64, String, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT l.id, l.name, u.display_name FROM ledgers l JOIN users u ON u.id = l.owner_user_id
         WHERE l.invite_token = ?",
    )
    .bind(token)
    .fetch_optional(&state.db)
    .await
}

async fn invite_page(
    current_user: Option<CurrentUser>,
    State(state): State<AppState>,
    session: Session,
    Path(token): Path<String>,
) -> Result<Response, AppError> {
    let Some((ledger_id, ledger_name, owner_name)) = find_invite(&state, &token).await? else {
        return Ok(not_found(INVALID_INVITE));
    };
    let Some(user) = current_user else {
        // ログインや新規登録が終わったら、この画面に戻す。
        let _ = session
            .insert(SESSION_AFTER_LOGIN_KEY, format!("/invite/{token}"))
            .await;
        return Ok(Redirect::to("/login").into_response());
    };
    let joined = ledger::find_editable(&state, user.id, ledger_id).await?;
    if joined.is_some() {
        return Ok(Redirect::to(&format!("/ledgers#ledger-{ledger_id}")).into_response());
    }
    Ok(InviteTemplate {
        display_name: user.display_name,
        current_user_id: user.id,
        current_user_avatar: user.avatar_image_path,
        current_user_is_admin: user.is_admin,
        token,
        ledger_name,
        owner_name,
    }
    .into_response())
}

async fn accept_invite(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Path(token): Path<String>,
) -> Result<Response, AppError> {
    let Some((ledger_id, ..)) = find_invite(&state, &token).await? else {
        return Ok(not_found(INVALID_INVITE));
    };
    sqlx::query(
        "INSERT OR IGNORE INTO ledger_members (ledger_id, user_id)
         SELECT id, ?1 FROM ledgers WHERE id = ?2 AND owner_user_id <> ?1",
    )
    .bind(current_user.id)
    .bind(ledger_id)
    .execute(&state.db)
    .await?;
    let _ = session.insert(SESSION_LEDGER_KEY, ledger_id).await;
    Ok(Redirect::to("/").into_response())
}
