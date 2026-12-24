//! ミックスのお気に入りとグループ。台帳を編集できる人だけが変更できる。
use crate::access::{back_to, Viewer};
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

const PAGE: &str = "/mixes/groups";
const FIND_GROUP: &str = "SELECT ledger_id FROM mix_groups WHERE id = ?";
const FIND_MIX: &str = "SELECT ledger_id FROM mixes WHERE id = ?";
const EMPTY_NAME: &str = "グループ名を入力してください。";
const SAME_NAME: &str = "同じ名前のグループが既にあります。";

pub fn router() -> Router<AppState> {
    Router::new()
        .route(PAGE, get(list).post(create))
        .route("/mixes/groups/{id}/rename", post(rename))
        .route("/mixes/groups/{id}/delete", post(delete))
        .route("/mixes/groups/{id}/mixes", post(set_mixes))
        .route("/mixes/{id}/favorite", post(set_favorite))
        .route("/mixes/{id}/groups", post(set_groups))
}

/// チェックボックスの1項目。
#[derive(sqlx::FromRow)]
pub(super) struct Choice {
    pub id: i64,
    pub name: String,
    pub selected: bool,
}

/// 台帳の全グループ。`mix_id`が入っているものに印を付ける。
pub(super) async fn choices_for_mix(
    state: &AppState,
    ledger_id: i64,
    mix_id: i64,
) -> Result<Vec<Choice>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, EXISTS (
                SELECT 1 FROM mix_group_items WHERE group_id = g.id AND mix_id = ?) AS selected
         FROM mix_groups g WHERE ledger_id = ? ORDER BY id",
    )
    .bind(mix_id)
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
}

struct Group {
    id: i64,
    name: String,
    mixes: Vec<Choice>,
}

impl Group {
    fn mix_count(&self) -> usize {
        self.mixes.iter().filter(|m| m.selected).count()
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "mix_groups.html")]
struct MixGroupsTemplate {
    viewer: Viewer,
    ledgers: Vec<LedgerOption>,
    ledger_switch_redirect: &'static str,
    error: Option<&'static str>,
    groups: Vec<Group>,
}

async fn render(
    viewer: Viewer,
    state: &AppState,
    error: Option<&'static str>,
) -> Result<Response, AppError> {
    let rows: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, name FROM mix_groups WHERE ledger_id = ? ORDER BY id")
            .bind(viewer.ledger.id)
            .fetch_all(&state.db)
            .await?;
    let mixes: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, name FROM mixes WHERE ledger_id = ? ORDER BY name")
            .bind(viewer.ledger.id)
            .fetch_all(&state.db)
            .await?;
    let items: std::collections::HashSet<(i64, i64)> = sqlx::query_as(
        "SELECT i.group_id, i.mix_id FROM mix_group_items i
         JOIN mix_groups g ON g.id = i.group_id WHERE g.ledger_id = ?",
    )
    .bind(viewer.ledger.id)
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .collect();
    let groups = rows
        .into_iter()
        .map(|(group_id, name)| Group {
            id: group_id,
            name,
            mixes: mixes
                .iter()
                .map(|(id, name)| Choice {
                    id: *id,
                    name: name.clone(),
                    selected: items.contains(&(group_id, *id)),
                })
                .collect(),
        })
        .collect();
    Ok(MixGroupsTemplate {
        ledgers: viewer.ledgers(state).await?,
        ledger_switch_redirect: PAGE,
        viewer,
        error,
        groups,
    }
    .into_response())
}

async fn list(viewer: Viewer, State(state): State<AppState>) -> Result<Response, AppError> {
    render(viewer, &state, None).await
}

#[derive(Deserialize)]
struct NameForm {
    name: String,
}

async fn create(
    viewer: Viewer,
    State(state): State<AppState>,
    Form(form): Form<NameForm>,
) -> Result<Response, AppError> {
    let name = form.name.trim();
    if name.is_empty() {
        return render(viewer, &state, Some(EMPTY_NAME)).await;
    }
    let result = sqlx::query("INSERT INTO mix_groups (ledger_id, name) VALUES (?, ?)")
        .bind(viewer.ledger.id)
        .bind(name)
        .execute(&state.db)
        .await;
    match result {
        Err(e) if is_unique_violation(&e) => render(viewer, &state, Some(SAME_NAME)).await,
        result => Ok(to_group(result?.last_insert_rowid())),
    }
}

fn to_group(id: i64) -> Response {
    Redirect::to(&format!("{PAGE}#group-{id}")).into_response()
}

async fn rename(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<NameForm>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_GROUP, id).await? {
        return Ok(back_to(&viewer, PAGE));
    }
    let name = form.name.trim();
    if name.is_empty() {
        return render(viewer, &state, Some(EMPTY_NAME)).await;
    }
    let result = sqlx::query("UPDATE mix_groups SET name = ? WHERE id = ?")
        .bind(name)
        .bind(id)
        .execute(&state.db)
        .await;
    match result {
        Err(e) if is_unique_violation(&e) => render(viewer, &state, Some(SAME_NAME)).await,
        result => {
            result?;
            Ok(to_group(id))
        }
    }
}

/// グループだけを消す。中のミックスは残る。
async fn delete(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if viewer.enter_item(&state, FIND_GROUP, id).await? {
        sqlx::query("DELETE FROM mix_groups WHERE id = ?")
            .bind(id)
            .execute(&state.db)
            .await?;
    }
    Ok(back_to(&viewer, PAGE))
}

/// 同じ名前の項目（チェックボックス）を複数受け取るため、組のまま読む。
type Pairs = Form<Vec<(String, String)>>;

fn ids<'a>(pairs: &'a [(String, String)], key: &'a str) -> impl Iterator<Item = i64> + 'a {
    pairs
        .iter()
        .filter(move |(k, _)| k == key)
        .filter_map(|(_, v)| v.parse().ok())
}

/// 別の台帳のミックスやグループは無視する。
const ADD_ITEM: &str = "INSERT OR IGNORE INTO mix_group_items (group_id, mix_id)
     SELECT g.id, m.id FROM mix_groups g JOIN mixes m ON m.ledger_id = g.ledger_id
     WHERE g.id = ? AND m.id = ?";

async fn set_mixes(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(pairs): Pairs,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_GROUP, id).await? {
        return Ok(back_to(&viewer, PAGE));
    }
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM mix_group_items WHERE group_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for mix_id in ids(&pairs, "mix_id") {
        sqlx::query(ADD_ITEM)
            .bind(id)
            .bind(mix_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(to_group(id))
}

/// ミックスの詳細画面から、入れるグループを選び直す。新しいグループも同時に作れる。
async fn set_groups(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(pairs): Pairs,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_MIX, id).await? {
        return Ok(back_to(&viewer, "/mixes"));
    }
    let mut group_ids: Vec<i64> = ids(&pairs, "group_id").collect();
    let new_name = pairs
        .iter()
        .find(|(k, _)| k == "new_group")
        .map_or("", |(_, v)| v.trim());

    let mut tx = state.db.begin().await?;
    if !new_name.is_empty() {
        // 同じ名前のグループがあれば、それに入れる。
        sqlx::query("INSERT OR IGNORE INTO mix_groups (ledger_id, name) VALUES (?, ?)")
            .bind(viewer.ledger.id)
            .bind(new_name)
            .execute(&mut *tx)
            .await?;
        let (group_id,): (i64,) =
            sqlx::query_as("SELECT id FROM mix_groups WHERE ledger_id = ? AND name = ?")
                .bind(viewer.ledger.id)
                .bind(new_name)
                .fetch_one(&mut *tx)
                .await?;
        group_ids.push(group_id);
    }
    sqlx::query("DELETE FROM mix_group_items WHERE mix_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for group_id in group_ids {
        sqlx::query(ADD_ITEM)
            .bind(group_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Redirect::to(&format!("/mixes/{id}")).into_response())
}

#[derive(Deserialize)]
struct FavoriteForm {
    #[serde(default)]
    favorite: String,
    #[serde(default)]
    redirect_to: String,
}

async fn set_favorite(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<FavoriteForm>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_MIX, id).await? {
        return Ok(back_to(&viewer, "/mixes"));
    }
    sqlx::query("UPDATE mixes SET is_favorite = ? WHERE id = ?")
        .bind(form.favorite == "1")
        .bind(id)
        .execute(&state.db)
        .await?;
    // 押した画面（絞り込み中の一覧など）に戻す。
    let target = Some(form.redirect_to)
        .filter(|p| p == "/mixes" || p.starts_with("/mixes?"))
        .unwrap_or_else(|| format!("/mixes/{id}"));
    Ok(Redirect::to(&target).into_response())
}
