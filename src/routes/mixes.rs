use crate::access;
use crate::auth::CurrentUser;
use crate::ledger::{self, LedgerOption};
use crate::models::{empty_string_as_none, none_if_empty, FlavorKind};
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Multipart, Path, Query, State};
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use std::collections::HashMap;
use tower_sessions::Session;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/mixes", get(list).post(create))
        .route("/mixes/new", get(new_form))
        .route("/mixes/{id}", get(show))
        .route("/mixes/{id}/rating", post(update_rating))
        .route("/mixes/{id}/notes", post(update_notes))
        .route("/mixes/{id}/visibility", post(update_visibility))
        .route("/mixes/{id}/edit", get(edit_form).post(update))
        .route("/mixes/{id}/delete", post(delete))
        .route("/mixes/{id}/consume", post(consume))
        .route("/mixes/{id}/makes/{log_id}/undo", post(undo_make))
        .route("/mixes/{id}/comments", post(create_comment))
        .route(
            "/mixes/{id}/comments/{comment_id}/delete",
            post(delete_comment),
        )
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct MixListItem {
    id: i64,
    name: String,
    avg_rating: Option<f64>,
}

#[derive(sqlx::FromRow)]
struct Thumbnail {
    name: String,
    image_path: Option<String>,
}

struct MixCard {
    id: i64,
    name: String,
    avg_rating: Option<f64>,
    thumbnails: Vec<Thumbnail>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct BrandRow {
    id: i64,
    name: String,
}

struct BrandFilterOption {
    id: i64,
    name: String,
    selected: bool,
}

struct KindOption {
    value: &'static str,
    label: &'static str,
    selected: bool,
}

#[derive(Debug, Deserialize)]
pub struct MixSearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    brand_id: Option<i64>,
    #[serde(default)]
    kind: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    user_id: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    ledger_id: Option<i64>,
}

#[derive(Template, WebTemplate)]
#[template(path = "mixes_list.html")]
struct MixesListTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    mixes: Vec<MixCard>,
    q: String,
    brand_options: Vec<BrandFilterOption>,
    kind_options: Vec<KindOption>,
    owner_display_name: Option<String>,
    target_user_id: i64,
    target_ledger_id: i64,
    ledgers: Vec<LedgerOption>,
    is_own: bool,
    ledger_switch_redirect: &'static str,
}

async fn list(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<MixSearchQuery>,
) -> impl IntoResponse {
    let target_user_id = query.user_id.unwrap_or(current_user.id);
    let is_own = target_user_id == current_user.id;
    if !access::can_view(&session, &state, current_user.id, target_user_id).await {
        return Redirect::to("/").into_response();
    }
    let target_ledger_id =
        ledger::resolve_target_ledger_id(&session, &state, target_user_id, is_own, query.ledger_id)
            .await;
    let ledgers = ledger::ledger_options(&state, target_user_id, target_ledger_id).await;

    let q_trim = query.q.trim().to_string();
    let like = format!("%{q_trim}%");
    let kind_filter = query.kind.trim().to_string();

    let mixes = sqlx::query_as::<_, MixListItem>(
        "SELECT DISTINCT m.id, m.name,
                (SELECT AVG(rating) FROM mix_ratings WHERE mix_id = m.id) AS avg_rating
         FROM mixes m
         WHERE m.ledger_id = ?
           AND (? = 1 OR m.is_public = 1)
           AND (? = '' OR m.name LIKE ? OR m.notes LIKE ? OR EXISTS (
                 SELECT 1 FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id JOIN brands b ON b.id = f.brand_id
                 WHERE mf.mix_id = m.id AND (f.name LIKE ? OR b.name LIKE ?)))
           AND (? IS NULL OR EXISTS (
                 SELECT 1 FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
                 WHERE mf.mix_id = m.id AND f.brand_id = ?))
           AND (? = '' OR EXISTS (
                 SELECT 1 FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
                 WHERE mf.mix_id = m.id AND f.flavor_kind = ?))
         ORDER BY m.name",
    )
    .bind(target_ledger_id)
    .bind(is_own)
    .bind(&q_trim)
    .bind(&like)
    .bind(&like)
    .bind(&like)
    .bind(&like)
    .bind(query.brand_id)
    .bind(query.brand_id)
    .bind(&kind_filter)
    .bind(&kind_filter)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut mix_cards = Vec::with_capacity(mixes.len());
    for mix in mixes {
        let thumbnails = sqlx::query_as::<_, Thumbnail>(
            "SELECT f.name, f.box_image_path AS image_path FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
             WHERE mf.mix_id = ? ORDER BY f.name LIMIT 4",
        )
        .bind(mix.id)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();

        mix_cards.push(MixCard {
            id: mix.id,
            name: mix.name,
            avg_rating: mix.avg_rating,
            thumbnails,
        });
    }

    let brands = sqlx::query_as::<_, BrandRow>(
        "SELECT id, name FROM brands WHERE ledger_id = ? ORDER BY name",
    )
    .bind(target_ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let brand_options = brands
        .into_iter()
        .map(|b| BrandFilterOption {
            selected: Some(b.id) == query.brand_id,
            id: b.id,
            name: b.name,
        })
        .collect();

    let kind_options = FlavorKind::all()
        .into_iter()
        .map(|k| KindOption {
            value: k.as_str(),
            label: k.label_ja(),
            selected: kind_filter == k.as_str(),
        })
        .collect();

    let owner_display_name = if is_own {
        None
    } else {
        sqlx::query_as::<_, (String,)>("SELECT display_name FROM users WHERE id = ?")
            .bind(target_user_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .map(|(n,)| n)
    };

    MixesListTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        current_user_is_admin: current_user.is_admin,
        mixes: mix_cards,
        q: query.q,
        brand_options,
        kind_options,
        owner_display_name,
        target_user_id,
        target_ledger_id,
        ledgers,
        is_own,
        ledger_switch_redirect: "/mixes",
    }
    .into_response()
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct FlavorRow {
    id: i64,
    name: String,
    brand_id: i64,
    brand_name: String,
    flavor_kind: String,
}

struct FlavorPick {
    id: i64,
    name: String,
    kind_label: &'static str,
}

struct BrandGroup {
    id: i64,
    name: String,
    flavors: Vec<FlavorPick>,
}

struct SelectedFlavor {
    id: i64,
    name: String,
    brand_name: String,
    ratio: String,
    grams: String,
}

/// 登録・編集フォームの入力値。エラー時にそのまま再表示できるよう文字列で保持する。
#[derive(Default)]
struct MixFormInput {
    name: String,
    notes: String,
    is_private: bool,
    flavor_ids: Vec<i64>,
    ratios: HashMap<i64, String>,
    grams: HashMap<i64, String>,
}

struct MixItem {
    flavor_id: i64,
    ratio: Option<f64>,
    grams: Option<f64>,
}

#[derive(Template, WebTemplate)]
#[template(path = "mix_form.html")]
struct MixFormTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    error: Option<String>,
    mix_id: Option<i64>,
    name: String,
    notes: String,
    is_private: bool,
    groups: Vec<BrandGroup>,
    selected: Vec<SelectedFlavor>,
}

async fn render_form(
    state: &AppState,
    current_user: CurrentUser,
    ledger_id: i64,
    mix_id: Option<i64>,
    input: MixFormInput,
    error: Option<String>,
) -> axum::response::Response {
    let rows = sqlx::query_as::<_, FlavorRow>(
        "SELECT f.id, f.name, b.id AS brand_id, b.name AS brand_name, f.flavor_kind
         FROM flavors f JOIN brands b ON b.id = f.brand_id
         WHERE f.ledger_id = ? ORDER BY b.name, b.id, f.name",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let selected = input
        .flavor_ids
        .iter()
        .filter_map(|id| rows.iter().find(|r| r.id == *id))
        .map(|r| SelectedFlavor {
            id: r.id,
            name: r.name.clone(),
            brand_name: r.brand_name.clone(),
            ratio: input.ratios.get(&r.id).cloned().unwrap_or_default(),
            grams: input.grams.get(&r.id).cloned().unwrap_or_default(),
        })
        .collect();

    let mut groups: Vec<BrandGroup> = Vec::new();
    for row in rows {
        let pick = FlavorPick {
            id: row.id,
            name: row.name,
            kind_label: FlavorKind::from_str_opt(&row.flavor_kind)
                .map(|k| k.label_ja())
                .unwrap_or("-"),
        };
        match groups.last_mut() {
            Some(g) if g.id == row.brand_id => g.flavors.push(pick),
            _ => groups.push(BrandGroup {
                id: row.brand_id,
                name: row.brand_name,
                flavors: vec![pick],
            }),
        }
    }

    MixFormTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        error,
        mix_id,
        name: input.name,
        notes: input.notes,
        is_private: input.is_private,
        groups,
        selected,
    }
    .into_response()
}

async fn read_form(mut multipart: Multipart) -> MixFormInput {
    let mut input = MixFormInput::default();
    while let Ok(Some(field)) = multipart.next_field().await {
        let field_name = field.name().unwrap_or_default().to_string();
        let text = field.text().await.unwrap_or_default().trim().to_string();
        match field_name.as_str() {
            "name" => input.name = text,
            "notes" => input.notes = text,
            "is_private" => input.is_private = true,
            "flavor_ids" => {
                if let Ok(id) = text.parse() {
                    if !input.flavor_ids.contains(&id) {
                        input.flavor_ids.push(id);
                    }
                }
            }
            other => {
                if let Some(Ok(id)) = other.strip_prefix("ratio_").map(str::parse) {
                    input.ratios.insert(id, text);
                } else if let Some(Ok(id)) = other.strip_prefix("grams_").map(str::parse) {
                    input.grams.insert(id, text);
                }
            }
        }
    }
    input
}

fn parse_amount(text: Option<&String>, max: f64, message: &str) -> Result<Option<f64>, String> {
    match text.map(|t| t.as_str()) {
        None | Some("") => Ok(None),
        Some(t) => match t.parse::<f64>() {
            Ok(v) if v > 0.0 && v <= max => Ok(Some(v)),
            _ => Err(message.to_string()),
        },
    }
}

fn validate(input: &MixFormInput) -> Result<Vec<MixItem>, String> {
    if input.name.is_empty() {
        return Err("ミックス名を入力してください。".to_string());
    }
    if input.flavor_ids.is_empty() {
        return Err("使用するフレーバーを1つ以上選択してください。".to_string());
    }
    let mut items = Vec::with_capacity(input.flavor_ids.len());
    for id in &input.flavor_ids {
        items.push(MixItem {
            flavor_id: *id,
            ratio: parse_amount(
                input.ratios.get(id),
                100.0,
                "配合割合は0より大きく100以下の数値で入力してください。",
            )?,
            grams: parse_amount(
                input.grams.get(id),
                100_000.0,
                "使用量は0より大きい数値で入力してください。",
            )?,
        });
    }
    // 33.3 + 33.3 + 33.4 のような端数の誤差は許容する。
    if items.iter().filter_map(|i| i.ratio).sum::<f64>() > 100.05 {
        return Err("配合割合の合計が100%を超えています。".to_string());
    }
    Ok(items)
}

/// ミックス本体と使用フレーバーをまとめて保存する。途中で失敗したら何も変更しない。
async fn save_mix(
    state: &AppState,
    owner_user_id: i64,
    ledger_id: i64,
    mix_id: Option<i64>,
    input: &MixFormInput,
    items: &[MixItem],
) -> Result<i64, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let id = match mix_id {
        Some(id) => {
            sqlx::query(
                "UPDATE mixes SET name = ?, notes = ?, is_public = ?, updated_at = datetime('now') WHERE id = ?",
            )
            .bind(&input.name)
            .bind(none_if_empty(&input.notes))
            .bind(!input.is_private)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            sqlx::query("DELETE FROM mix_flavors WHERE mix_id = ?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            id
        }
        None => sqlx::query(
            "INSERT INTO mixes (owner_user_id, ledger_id, name, notes, is_public) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(owner_user_id)
        .bind(ledger_id)
        .bind(&input.name)
        .bind(none_if_empty(&input.notes))
        .bind(!input.is_private)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid(),
    };
    for item in items {
        // 他人のフレーバーや別の台帳のフレーバーは混ぜられない。
        let inserted = sqlx::query(
            "INSERT INTO mix_flavors (mix_id, flavor_id, ratio_percent, grams)
             SELECT ?, id, ?, ? FROM flavors WHERE id = ? AND owner_user_id = ? AND ledger_id = ?",
        )
        .bind(id)
        .bind(item.ratio)
        .bind(item.grams)
        .bind(item.flavor_id)
        .bind(owner_user_id)
        .bind(ledger_id)
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }
    }
    tx.commit().await?;
    Ok(id)
}

async fn validate_and_save(
    state: &AppState,
    owner_user_id: i64,
    ledger_id: i64,
    mix_id: Option<i64>,
    input: &MixFormInput,
) -> Result<i64, String> {
    let items = validate(input)?;
    save_mix(state, owner_user_id, ledger_id, mix_id, input, &items)
        .await
        .map_err(|e| match e {
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                "同じ名前のミックスが既にあります。同じレシピをもう一度作った場合は、登録済みのミックスを開いて「作った」を押すと日付ごとに記録できます。".to_string()
            }
            sqlx::Error::RowNotFound => {
                "選択したフレーバーが見つかりません。選び直してください。".to_string()
            }
            e => {
                tracing::error!("saving mix failed: {e}");
                "ミックスの保存に失敗しました。".to_string()
            }
        })
}

async fn new_form(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
) -> impl IntoResponse {
    let ledger_id = ledger::active_ledger_id(&session, &state, current_user.id).await;
    let input = MixFormInput::default();
    render_form(&state, current_user, ledger_id, None, input, None).await
}

async fn create(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    multipart: Multipart,
) -> axum::response::Response {
    let ledger_id = ledger::active_ledger_id(&session, &state, current_user.id).await;
    let input = read_form(multipart).await;
    match validate_and_save(&state, current_user.id, ledger_id, None, &input).await {
        Ok(id) => Redirect::to(&format!("/mixes/{id}")).into_response(),
        Err(e) => render_form(&state, current_user, ledger_id, None, input, Some(e)).await,
    }
}

async fn owned_mix_ledger(state: &AppState, id: i64, user_id: i64) -> Option<i64> {
    sqlx::query_as::<_, (i64,)>("SELECT ledger_id FROM mixes WHERE id = ? AND owner_user_id = ?")
        .bind(id)
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .map(|(l,)| l)
}

async fn edit_form(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> axum::response::Response {
    let Some(ledger_id) = owned_mix_ledger(&state, id, current_user.id).await else {
        return Redirect::to("/mixes").into_response();
    };
    let Ok((name, notes, is_public)) = sqlx::query_as::<_, (String, Option<String>, bool)>(
        "SELECT name, notes, is_public FROM mixes WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
    else {
        return Redirect::to("/mixes").into_response();
    };
    let mut input = MixFormInput {
        name,
        notes: notes.unwrap_or_default(),
        is_private: !is_public,
        ..Default::default()
    };
    let items = sqlx::query_as::<_, (i64, Option<f64>, Option<f64>)>(
        "SELECT flavor_id, ratio_percent, grams FROM mix_flavors WHERE mix_id = ? ORDER BY rowid",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    for (flavor_id, ratio, grams) in items {
        input.flavor_ids.push(flavor_id);
        if let Some(r) = ratio {
            input.ratios.insert(flavor_id, r.to_string());
        }
        if let Some(g) = grams {
            input.grams.insert(flavor_id, g.to_string());
        }
    }
    render_form(&state, current_user, ledger_id, Some(id), input, None).await
}

async fn update(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    multipart: Multipart,
) -> axum::response::Response {
    let Some(ledger_id) = owned_mix_ledger(&state, id, current_user.id).await else {
        return Redirect::to("/mixes").into_response();
    };
    let input = read_form(multipart).await;
    match validate_and_save(&state, current_user.id, ledger_id, Some(id), &input).await {
        Ok(id) => Redirect::to(&format!("/mixes/{id}")).into_response(),
        Err(e) => render_form(&state, current_user, ledger_id, Some(id), input, Some(e)).await,
    }
}

async fn delete(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let _ = sqlx::query("DELETE FROM mixes WHERE id = ? AND owner_user_id = ?")
        .bind(id)
        .bind(current_user.id)
        .execute(&state.db)
        .await;
    Redirect::to("/mixes")
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct MixDetailRow {
    id: i64,
    owner_user_id: i64,
    name: String,
    notes: Option<String>,
    is_public: bool,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct MixFlavorRow {
    id: i64,
    name: String,
    box_image_path: Option<String>,
    ratio_percent: Option<f64>,
    grams: Option<f64>,
}

struct MixSegment {
    /// 1〜8。9種類目以降は0（共通のグレー）。
    color: usize,
    name: String,
    percent: f64,
}

/// 配合バーの内訳。割合(%)があればそれを、無ければ使用量(g)の比率を使う。
fn mix_segments(flavors: &[MixFlavorRow]) -> Vec<MixSegment> {
    let use_ratio = flavors.iter().any(|f| f.ratio_percent.is_some());
    let values: Vec<f64> = flavors
        .iter()
        .map(|f| if use_ratio { f.ratio_percent } else { f.grams }.unwrap_or(0.0))
        .collect();
    // 割合の合計が100%未満なら、余りは空白のまま見せる。
    let sum = values.iter().sum::<f64>();
    let total = if use_ratio { sum.max(100.0) } else { sum };
    flavors
        .iter()
        .zip(values)
        .enumerate()
        .filter(|(_, (_, v))| *v > 0.0)
        .map(|(i, (f, v))| MixSegment {
            color: if i < 8 { i + 1 } else { 0 },
            name: f.name.clone(),
            percent: v / total * 100.0,
        })
        .collect()
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct MakeLogRow {
    id: i64,
    made_on: String,
    item_count: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct CommentRow {
    id: i64,
    user_id: i64,
    display_name: String,
    body: String,
    visible_to_others: i64,
}

struct CommentView {
    id: i64,
    display_name: String,
    body: String,
    is_mine: bool,
    hidden_from_others: bool,
}

#[derive(Template, WebTemplate)]
#[template(path = "mix_show.html")]
struct MixShowTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    id: i64,
    name: String,
    owner_user_id: i64,
    notes: String,
    avg_rating: Option<f64>,
    rating_count: i64,
    avg_star_filled: [bool; 5],
    your_star_filled: [bool; 5],
    flavors: Vec<MixFlavorRow>,
    segments: Vec<MixSegment>,
    make_logs: Vec<MakeLogRow>,
    today: String,
    comments: Vec<CommentView>,
    is_owner: bool,
    is_public: bool,
}

async fn show(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let mix = sqlx::query_as::<_, MixDetailRow>(
        "SELECT id, owner_user_id, name, notes, is_public FROM mixes WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some(mix) = mix else {
        return Redirect::to("/mixes").into_response();
    };
    if !can_view_mix(&session, &state, current_user.id, id).await {
        return Redirect::to("/mixes").into_response();
    }
    let is_owner = mix.owner_user_id == current_user.id;

    let flavors = sqlx::query_as::<_, MixFlavorRow>(
        "SELECT f.id, f.name, f.box_image_path, mf.ratio_percent, mf.grams
         FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
         WHERE mf.mix_id = ? ORDER BY mf.rowid",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let (avg_rating, rating_count): (Option<f64>, i64) =
        sqlx::query_as("SELECT AVG(rating), COUNT(*) FROM mix_ratings WHERE mix_id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await
            .unwrap_or((None, 0));

    let your_rating: Option<i64> = sqlx::query_as::<_, (i64,)>(
        "SELECT rating FROM mix_ratings WHERE mix_id = ? AND user_id = ?",
    )
    .bind(id)
    .bind(current_user.id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .map(|(r,)| r);

    let avg_rounded = avg_rating.map(|v| v.round() as i64).unwrap_or(0);
    let mut avg_star_filled = [false; 5];
    for (i, filled) in avg_star_filled.iter_mut().enumerate() {
        *filled = (i as i64) < avg_rounded;
    }
    let your_rating_value = your_rating.unwrap_or(0);
    let mut your_star_filled = [false; 5];
    for (i, filled) in your_star_filled.iter_mut().enumerate() {
        *filled = (i as i64) < your_rating_value;
    }

    let comment_rows = sqlx::query_as::<_, CommentRow>(
        "SELECT c.id, c.user_id, u.display_name, c.body, c.visible_to_others
         FROM mix_comments c JOIN users u ON u.id = c.user_id
         WHERE c.mix_id = ? AND (c.visible_to_others = 1 OR c.user_id = ?)
         ORDER BY c.created_at",
    )
    .bind(id)
    .bind(current_user.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let comments = comment_rows
        .into_iter()
        .map(|c| CommentView {
            id: c.id,
            display_name: c.display_name,
            body: c.body,
            is_mine: c.user_id == current_user.id,
            hidden_from_others: c.visible_to_others == 0,
        })
        .collect();

    let make_logs = sqlx::query_as::<_, MakeLogRow>(
        "SELECT l.id, l.made_on,
                (SELECT COUNT(*) FROM mix_make_log_items i WHERE i.log_id = l.id) AS item_count
         FROM mix_make_logs l WHERE l.mix_id = ? ORDER BY l.made_on DESC, l.id DESC",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let today = sqlx::query_as::<_, (String,)>("SELECT date('now', '+9 hours')")
        .fetch_one(&state.db)
        .await
        .map(|(d,)| d)
        .unwrap_or_default();

    MixShowTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        current_user_is_admin: current_user.is_admin,
        id: mix.id,
        name: mix.name,
        owner_user_id: mix.owner_user_id,
        notes: mix.notes.unwrap_or_default(),
        avg_rating,
        rating_count,
        avg_star_filled,
        your_star_filled,
        segments: mix_segments(&flavors),
        flavors,
        make_logs,
        today,
        comments,
        is_owner,
        is_public: mix.is_public,
    }
    .into_response()
}

/// 本人、または共有URLを開いた人が見る公開ミックスだけを許可する。
async fn can_view_mix(session: &Session, state: &AppState, viewer_id: i64, mix_id: i64) -> bool {
    let row =
        sqlx::query_as::<_, (i64, bool)>("SELECT owner_user_id, is_public FROM mixes WHERE id = ?")
            .bind(mix_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    match row {
        Some((owner_id, _)) if owner_id == viewer_id => true,
        Some((owner_id, true)) => access::can_view(session, state, viewer_id, owner_id).await,
        _ => false,
    }
}

async fn ensure_owner(state: &AppState, id: i64, owner_user_id: i64) -> bool {
    sqlx::query_as::<_, (i64,)>("SELECT owner_user_id FROM mixes WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .map(|(o,)| o == owner_user_id)
        .unwrap_or(false)
}

#[derive(Deserialize)]
pub struct RatingForm {
    rating: i64,
}

async fn update_rating(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    Form(form): Form<RatingForm>,
) -> impl IntoResponse {
    if !(1..=5).contains(&form.rating) {
        return Redirect::to(&format!("/mixes/{id}"));
    }
    if !can_view_mix(&session, &state, current_user.id, id).await {
        return Redirect::to("/mixes");
    }
    let _ = sqlx::query(
        "INSERT INTO mix_ratings (mix_id, user_id, rating) VALUES (?, ?, ?)
         ON CONFLICT(mix_id, user_id) DO UPDATE SET rating = excluded.rating, updated_at = datetime('now')",
    )
    .bind(id)
    .bind(current_user.id)
    .bind(form.rating)
    .execute(&state.db)
    .await;
    Redirect::to(&format!("/mixes/{id}"))
}

#[derive(Deserialize)]
pub struct NotesForm {
    notes: String,
}

async fn update_notes(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<NotesForm>,
) -> impl IntoResponse {
    if !ensure_owner(&state, id, current_user.id).await {
        return Redirect::to("/mixes");
    }
    let _ = sqlx::query("UPDATE mixes SET notes = ?, updated_at = datetime('now') WHERE id = ?")
        .bind(form.notes)
        .bind(id)
        .execute(&state.db)
        .await;
    Redirect::to(&format!("/mixes/{id}"))
}

#[derive(Deserialize)]
pub struct VisibilityForm {
    #[serde(default)]
    is_public: Option<String>,
}

async fn update_visibility(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<VisibilityForm>,
) -> impl IntoResponse {
    if !ensure_owner(&state, id, current_user.id).await {
        return Redirect::to("/mixes");
    }
    let _ =
        sqlx::query("UPDATE mixes SET is_public = ?, updated_at = datetime('now') WHERE id = ?")
            .bind(form.is_public.as_deref() == Some("1"))
            .bind(id)
            .execute(&state.db)
            .await;
    Redirect::to(&format!("/mixes/{id}"))
}

#[derive(Deserialize)]
pub struct ConsumeForm {
    #[serde(default)]
    made_on: String,
}

/// 「作った」操作: 日付を履歴に残し、レシピの各フレーバーのグラム数を、容量(capacity_grams)が
/// 設定されているフレーバーに限って在庫（remaining_percent）から差し引く。
async fn consume(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<ConsumeForm>,
) -> impl IntoResponse {
    if !ensure_owner(&state, id, current_user.id).await {
        return Redirect::to("/mixes");
    }
    if let Err(e) = record_make(&state, id, &form.made_on).await {
        tracing::error!("recording mix make failed: {e}");
    }
    Redirect::to(&format!("/mixes/{id}"))
}

async fn record_make(state: &AppState, mix_id: i64, made_on: &str) -> Result<(), sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let log_id = sqlx::query(
        "INSERT INTO mix_make_logs (mix_id, made_on)
         VALUES (?, COALESCE(date(NULLIF(?, '')), date('now', '+9 hours')))",
    )
    .bind(mix_id)
    .bind(made_on)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();

    let rows = sqlx::query_as::<_, (i64, f64, f64, f64)>(
        "SELECT f.id, mf.grams, f.capacity_grams, f.remaining_percent
         FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
         WHERE mf.mix_id = ? AND mf.grams > 0 AND f.capacity_grams > 0",
    )
    .bind(mix_id)
    .fetch_all(&mut *tx)
    .await?;

    for (flavor_id, grams, capacity, remaining) in rows {
        // 在庫より多くは減らさない。取り消し時に戻しすぎないよう、実際に減らした量を記録する。
        let used = (grams / capacity * 100.0).min(remaining);
        sqlx::query(
            "UPDATE flavors SET remaining_percent = MAX(0, remaining_percent - ?), updated_at = datetime('now') WHERE id = ?",
        )
        .bind(used)
        .bind(flavor_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO mix_make_log_items (log_id, flavor_id, percent_used) VALUES (?, ?, ?)",
        )
        .bind(log_id)
        .bind(flavor_id)
        .bind(used)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

/// 「作った」の取り消し: その回に減らした分を在庫へ戻し、履歴を消す。
async fn undo_make(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path((id, log_id)): Path<(i64, i64)>,
) -> impl IntoResponse {
    if !ensure_owner(&state, id, current_user.id).await {
        return Redirect::to("/mixes");
    }
    if let Err(e) = revert_make(&state, id, log_id).await {
        tracing::error!("undoing mix make failed: {e}");
    }
    Redirect::to(&format!("/mixes/{id}"))
}

async fn revert_make(state: &AppState, mix_id: i64, log_id: i64) -> Result<(), sqlx::Error> {
    let mut tx = state.db.begin().await?;
    sqlx::query(
        "UPDATE flavors
         SET remaining_percent = MIN(100, remaining_percent + i.percent_used),
             updated_at = datetime('now')
         FROM mix_make_log_items i JOIN mix_make_logs l ON l.id = i.log_id
         WHERE i.flavor_id = flavors.id AND l.id = ? AND l.mix_id = ?",
    )
    .bind(log_id)
    .bind(mix_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM mix_make_logs WHERE id = ? AND mix_id = ?")
        .bind(log_id)
        .bind(mix_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

#[derive(Deserialize)]
pub struct CommentForm {
    body: String,
    #[serde(default)]
    visible_to_others: Option<String>,
}

async fn create_comment(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    Form(form): Form<CommentForm>,
) -> impl IntoResponse {
    let body = form.body.trim().to_string();
    if body.is_empty() {
        return Redirect::to(&format!("/mixes/{id}"));
    }
    if !can_view_mix(&session, &state, current_user.id, id).await {
        return Redirect::to("/mixes");
    }
    let visible = form.visible_to_others.is_some();
    let _ = sqlx::query(
        "INSERT INTO mix_comments (mix_id, user_id, body, visible_to_others) VALUES (?, ?, ?, ?)",
    )
    .bind(id)
    .bind(current_user.id)
    .bind(&body)
    .bind(visible)
    .execute(&state.db)
    .await;
    Redirect::to(&format!("/mixes/{id}"))
}

async fn delete_comment(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path((id, comment_id)): Path<(i64, i64)>,
) -> impl IntoResponse {
    let _ = sqlx::query("DELETE FROM mix_comments WHERE id = ? AND mix_id = ? AND user_id = ?")
        .bind(comment_id)
        .bind(id)
        .bind(current_user.id)
        .execute(&state.db)
        .await;
    Redirect::to(&format!("/mixes/{id}"))
}
