use super::mix_groups::{self, Choice};
use crate::access::{back_to, IdPath, Viewer};
use crate::auth::CurrentUser;
use crate::error::{is_unique_violation, AppError};
use crate::image_upload::save_uploaded_image;
use crate::ledger::LedgerOption;
use crate::models::{empty_string_as_none, none_if_empty, FlavorKind};
use crate::pricing::{mix_cost, MixCost, Portion, PriceBook, UnitPrice};
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Multipart, OriginalUri, Path, Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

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
    is_favorite: bool,
    image_path: Option<String>,
}

#[derive(Clone, sqlx::FromRow)]
struct Thumbnail {
    mix_id: i64,
    name: String,
    image_path: Option<String>,
}

#[derive(sqlx::FromRow)]
struct PortionRow {
    mix_id: i64,
    ratio_percent: Option<f64>,
    grams: Option<f64>,
    brand_id: i64,
    price_yen: Option<f64>,
    capacity_grams: Option<f64>,
}

#[derive(Clone)]
struct MixCard {
    /// ミックス自体の画像。なければ`thumbnails`を並べる。
    image_path: Option<String>,
    id: i64,
    name: String,
    avg_rating: Option<f64>,
    thumbnails: Vec<Thumbnail>,
    is_favorite: bool,
    /// 原価。共有画面では出さない。
    cost: Option<String>,
}

struct GroupOption {
    value: String,
    label: String,
    selected: bool,
}

/// 一覧の見出し1つ分。同じミックスが、お気に入りとグループの両方に出ることがある。
struct MixSection {
    key: String,
    title: String,
    cards: Vec<MixCard>,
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

const FAVORITES: &str = "favorite";
const UNGROUPED: &str = "none";

#[derive(Debug, Deserialize)]
pub struct MixSearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    brand_id: Option<i64>,
    #[serde(default)]
    kind: String,
    /// グループのID、`FAVORITES`、`UNGROUPED`のいずれか。
    #[serde(default)]
    group: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "mixes_list.html")]
struct MixesListTemplate {
    viewer: Viewer,
    mix_count: usize,
    sections: Vec<MixSection>,
    /// 絞り込み中は、閉じた見出しに結果が隠れないよう、開閉の記憶を使わない。
    filtering: bool,
    current_url: String,
    group_options: Vec<GroupOption>,
    q: String,
    brand_options: Vec<BrandFilterOption>,
    kind_options: Vec<KindOption>,
    ledgers: Vec<LedgerOption>,
    ledger_switch_redirect: &'static str,
}

/// お気に入り、各グループ、どれにも入っていないものの順に分ける。空の見出しは出さない。
fn into_sections(
    ledger_id: i64,
    cards: Vec<MixCard>,
    groups: &[(i64, String)],
    items: &HashSet<(i64, i64)>,
) -> Vec<MixSection> {
    let pick = |key: String, title: &str, keep: &dyn Fn(&MixCard) -> bool| MixSection {
        key,
        title: title.to_string(),
        cards: cards.iter().filter(|c| keep(c)).cloned().collect(),
    };
    let mut sections = vec![pick(
        format!("favorite-{ledger_id}"),
        "★ お気に入り",
        &|c| c.is_favorite,
    )];
    for (id, name) in groups {
        sections.push(pick(id.to_string(), name, &|c| {
            items.contains(&(*id, c.id))
        }));
    }
    sections.push(pick(
        format!("other-{ledger_id}"),
        "その他のミックス",
        &|c| !c.is_favorite && !groups.iter().any(|(id, _)| items.contains(&(*id, c.id))),
    ));
    sections.retain(|s| !s.cards.is_empty());
    sections
}

pub(super) async fn list(
    viewer: Viewer,
    State(state): State<AppState>,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<MixSearchQuery>,
) -> Result<Response, AppError> {
    // 共有画面では、見せられるミックスがないグループは名前も出さない。
    let groups: Vec<(i64, String)> = sqlx::query_as(
        "SELECT g.id, g.name FROM mix_groups g
         WHERE g.ledger_id = ? AND (? OR EXISTS (
           SELECT 1 FROM mix_group_items i JOIN mixes m ON m.id = i.mix_id
           WHERE i.group_id = g.id AND m.is_public = 1))
         ORDER BY g.id",
    )
    .bind(viewer.ledger.id)
    .bind(viewer.can_edit())
    .fetch_all(&state.db)
    .await?;
    let mut choices = vec![(FAVORITES.to_string(), "お気に入り".to_string())];
    choices.extend(
        groups
            .iter()
            .map(|(id, name)| (id.to_string(), name.clone())),
    );
    if !groups.is_empty() {
        choices.push((UNGROUPED.to_string(), "グループなし".to_string()));
    }
    let group_options: Vec<GroupOption> = choices
        .into_iter()
        .map(|(value, label)| GroupOption {
            selected: value == query.group,
            value,
            label,
        })
        .collect();
    let selected_group = group_options.iter().find(|o| o.selected);
    let group_filter = selected_group.map_or("", |o| o.value.as_str());

    let q_trim = query.q.trim().to_string();
    let like = format!("%{q_trim}%");
    let kind_filter = query.kind.trim().to_string();

    let mixes = sqlx::query_as::<_, MixListItem>(
        "SELECT DISTINCT m.id, m.name,
                (SELECT AVG(rating) FROM mix_ratings WHERE mix_id = m.id) AS avg_rating,
                m.is_favorite, m.image_path
         FROM mixes m
         WHERE m.ledger_id = ?
           AND (? = 1 OR m.is_public = 1)
           AND (? = '' OR m.name LIKE ? OR (? AND m.notes LIKE ?) OR EXISTS (
                 SELECT 1 FROM mix_group_items i JOIN mix_groups g ON g.id = i.group_id
                 WHERE i.mix_id = m.id AND g.name LIKE ?) OR EXISTS (
                 SELECT 1 FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id JOIN brands b ON b.id = f.brand_id
                 WHERE mf.mix_id = m.id AND (f.name LIKE ? OR b.name LIKE ?)))
           AND (? IS NULL OR EXISTS (
                 SELECT 1 FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
                 WHERE mf.mix_id = m.id AND f.brand_id = ?))
           AND (? = '' OR EXISTS (
                 SELECT 1 FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
                 WHERE mf.mix_id = m.id AND f.flavor_kind = ?))
           AND CASE ? WHEN '' THEN 1 WHEN 'favorite' THEN m.is_favorite
                 WHEN 'none' THEN NOT EXISTS (SELECT 1 FROM mix_group_items WHERE mix_id = m.id)
                 ELSE EXISTS (SELECT 1 FROM mix_group_items WHERE mix_id = m.id AND group_id = CAST(? AS INTEGER)) END
         ORDER BY m.name",
    )
    .bind(viewer.ledger.id)
    .bind(viewer.can_edit())
    .bind(&q_trim)
    .bind(&like)
    .bind(viewer.logged_in())
    .bind(&like)
    .bind(&like)
    .bind(&like)
    .bind(&like)
    .bind(query.brand_id)
    .bind(query.brand_id)
    .bind(&kind_filter)
    .bind(&kind_filter)
    .bind(group_filter)
    .bind(group_filter)
    .fetch_all(&state.db)
    .await?;

    // サムネイルは台帳の分をまとめて取り、ミックスごとに先頭の4つを使う。
    let mut thumbnails: HashMap<i64, Vec<Thumbnail>> = HashMap::new();
    let rows = sqlx::query_as::<_, Thumbnail>(
        "SELECT mf.mix_id, f.name, f.box_image_path AS image_path
         FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id JOIN mixes m ON m.id = mf.mix_id
         WHERE m.ledger_id = ? ORDER BY f.name",
    )
    .bind(viewer.ledger.id)
    .fetch_all(&state.db)
    .await?;
    for row in rows {
        let list = thumbnails.entry(row.mix_id).or_default();
        if list.len() < 4 {
            list.push(row);
        }
    }
    let mut portions: HashMap<i64, Vec<Portion>> = HashMap::new();
    if viewer.can_edit() {
        let book = PriceBook::load(&state, viewer.ledger.id).await?;
        let rows = sqlx::query_as::<_, PortionRow>(
            "SELECT mf.mix_id, mf.ratio_percent, mf.grams, f.brand_id, f.price_yen, f.capacity_grams
             FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id JOIN mixes m ON m.id = mf.mix_id
             WHERE m.ledger_id = ?",
        )
        .bind(viewer.ledger.id)
        .fetch_all(&state.db)
        .await?;
        for row in rows {
            portions.entry(row.mix_id).or_default().push(Portion {
                ratio_percent: row.ratio_percent,
                grams: row.grams,
                unit: book.unit_price(row.brand_id, row.price_yen, row.capacity_grams),
            });
        }
    }
    let mix_cards: Vec<MixCard> = mixes
        .into_iter()
        .map(|mix| MixCard {
            image_path: mix.image_path,
            thumbnails: thumbnails.remove(&mix.id).unwrap_or_default(),
            cost: portions
                .get(&mix.id)
                .and_then(|p| mix_cost(p))
                .map(|c| c.total_text()),
            id: mix.id,
            name: mix.name,
            avg_rating: mix.avg_rating,
            is_favorite: mix.is_favorite,
        })
        .collect();

    let mix_count = mix_cards.len();
    let filtering = selected_group.is_some()
        || !q_trim.is_empty()
        || !kind_filter.is_empty()
        || query.brand_id.is_some();
    let sections = match selected_group {
        Some(option) => vec![MixSection {
            key: option.value.clone(),
            title: option.label.clone(),
            cards: mix_cards,
        }],
        None => {
            let items: HashSet<(i64, i64)> = sqlx::query_as(
                "SELECT i.group_id, i.mix_id FROM mix_group_items i
                 JOIN mix_groups g ON g.id = i.group_id WHERE g.ledger_id = ?",
            )
            .bind(viewer.ledger.id)
            .fetch_all(&state.db)
            .await?
            .into_iter()
            .collect();
            into_sections(viewer.ledger.id, mix_cards, &groups, &items)
        }
    };

    let brands = sqlx::query_as::<_, BrandRow>(
        "SELECT id, name FROM brands WHERE ledger_id = ? ORDER BY name",
    )
    .bind(viewer.ledger.id)
    .fetch_all(&state.db)
    .await?;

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

    Ok(MixesListTemplate {
        ledgers: viewer.ledgers(&state).await?,
        viewer,
        mix_count,
        sections,
        filtering,
        current_url: uri.to_string(),
        group_options,
        q: query.q,
        brand_options,
        kind_options,
        ledger_switch_redirect: "/mixes",
    }
    .into_response())
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct FlavorRow {
    id: i64,
    name: String,
    brand_id: i64,
    brand_name: String,
    flavor_kind: String,
    price_yen: Option<f64>,
    capacity_grams: Option<f64>,
}

struct FlavorPick {
    id: i64,
    name: String,
    kind_label: &'static str,
    /// 1gあたりの円。わからなければ空。
    unit: String,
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
    /// 今回アップロードされた画像。
    image_path: Option<String>,
    remove_image: bool,
    upload_error: Option<String>,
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
    /// 保存済みの画像。
    image_path: Option<String>,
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
) -> Result<Response, AppError> {
    let rows = sqlx::query_as::<_, FlavorRow>(
        "SELECT f.id, f.name, b.id AS brand_id, b.name AS brand_name, f.flavor_kind,
                f.price_yen, f.capacity_grams
         FROM flavors f JOIN brands b ON b.id = f.brand_id
         WHERE f.ledger_id = ? ORDER BY b.name, b.id, f.name",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await?;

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

    let book = PriceBook::load(state, ledger_id).await?;
    let mut groups: Vec<BrandGroup> = Vec::new();
    for row in rows {
        let pick = FlavorPick {
            unit: book
                .unit_price(row.brand_id, row.price_yen, row.capacity_grams)
                .map(|u| u.per_gram().to_string())
                .unwrap_or_default(),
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

    let (image_path,): (Option<String>,) =
        sqlx::query_as("SELECT (SELECT image_path FROM mixes WHERE id = ?)")
            .bind(mix_id)
            .fetch_one(&state.db)
            .await?;

    Ok(MixFormTemplate {
        image_path,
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
    .into_response())
}

async fn read_form(mut multipart: Multipart, upload_dir: &str) -> MixFormInput {
    let mut input = MixFormInput::default();
    while let Ok(Some(field)) = multipart.next_field().await {
        let field_name = field.name().unwrap_or_default().to_string();
        if field_name == "image" {
            match save_uploaded_image(field, upload_dir, "mixes").await {
                Ok(uploaded) => input.image_path = uploaded.map(|u| u.relative_path),
                Err(e) => input.upload_error = Some(e),
            }
            continue;
        }
        let text = field.text().await.unwrap_or_default().trim().to_string();
        match field_name.as_str() {
            "name" => input.name = text,
            "notes" => input.notes = text,
            "is_private" => input.is_private = true,
            "remove_image" => input.remove_image = true,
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
    if let Some(e) = &input.upload_error {
        return Err(e.clone());
    }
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
                "UPDATE mixes SET name = ?, notes = ?, is_public = ?,
                        image_path = CASE WHEN ? THEN ? ELSE image_path END,
                        updated_at = datetime('now') WHERE id = ?",
            )
            .bind(&input.name)
            .bind(none_if_empty(&input.notes))
            .bind(!input.is_private)
            .bind(input.image_path.is_some() || input.remove_image)
            .bind(&input.image_path)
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
            "INSERT INTO mixes (owner_user_id, ledger_id, name, notes, is_public, image_path) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(owner_user_id)
        .bind(ledger_id)
        .bind(&input.name)
        .bind(none_if_empty(&input.notes))
        .bind(!input.is_private)
        .bind(&input.image_path)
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
    viewer: &Viewer,
    mix_id: Option<i64>,
    input: &MixFormInput,
) -> Result<Result<i64, String>, sqlx::Error> {
    let items = match validate(input) {
        Ok(items) => items,
        Err(e) => return Ok(Err(e)),
    };
    let ledger = &viewer.ledger;
    match save_mix(state, ledger.owner_user_id, ledger.id, mix_id, input, &items).await {
        Ok(id) => Ok(Ok(id)),
        Err(e) if is_unique_violation(&e) => Ok(Err("同じ名前のミックスが既にあります。同じレシピをもう一度作った場合は、登録済みのミックスを開いて「作った」を押すと日付ごとに記録できます。".to_string())),
        Err(sqlx::Error::RowNotFound) => Ok(Err(
            "選択したフレーバーが見つかりません。選び直してください。".to_string(),
        )),
        Err(e) => Err(e),
    }
}

const FIND_LEDGER: &str = "SELECT ledger_id FROM mixes WHERE id = ?";

async fn new_form(
    current_user: CurrentUser,
    viewer: Viewer,
    State(state): State<AppState>,
) -> Result<Response, AppError> {
    let input = MixFormInput::default();
    render_form(&state, current_user, viewer.ledger.id, None, input, None).await
}

async fn create(
    current_user: CurrentUser,
    viewer: Viewer,
    State(state): State<AppState>,
    multipart: Multipart,
) -> Result<Response, AppError> {
    save(
        current_user,
        viewer,
        &state,
        None,
        read_form(multipart, &state.upload_dir).await,
    )
    .await
}

async fn save(
    current_user: CurrentUser,
    viewer: Viewer,
    state: &AppState,
    mix_id: Option<i64>,
    input: MixFormInput,
) -> Result<Response, AppError> {
    match validate_and_save(state, &viewer, mix_id, &input).await? {
        Ok(id) => Ok(Redirect::to(&format!("/mixes/{id}")).into_response()),
        Err(e) => {
            render_form(
                state,
                current_user,
                viewer.ledger.id,
                mix_id,
                input,
                Some(e),
            )
            .await
        }
    }
}

async fn edit_form(
    current_user: CurrentUser,
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/mixes"));
    }
    let (name, notes, is_public): (String, Option<String>, bool) =
        sqlx::query_as("SELECT name, notes, is_public FROM mixes WHERE id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await?;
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
    .await?;
    for (flavor_id, ratio, grams) in items {
        input.flavor_ids.push(flavor_id);
        if let Some(r) = ratio {
            input.ratios.insert(flavor_id, r.to_string());
        }
        if let Some(g) = grams {
            input.grams.insert(flavor_id, g.to_string());
        }
    }
    render_form(
        &state,
        current_user,
        viewer.ledger.id,
        Some(id),
        input,
        None,
    )
    .await
}

async fn update(
    current_user: CurrentUser,
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    multipart: Multipart,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/mixes"));
    }
    save(
        current_user,
        viewer,
        &state,
        Some(id),
        read_form(multipart, &state.upload_dir).await,
    )
    .await
}

async fn delete(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if viewer.enter_item(&state, FIND_LEDGER, id).await? {
        sqlx::query("DELETE FROM mixes WHERE id = ?")
            .bind(id)
            .execute(&state.db)
            .await?;
    }
    Ok(Redirect::to("/mixes").into_response())
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct MixDetailRow {
    id: i64,
    name: String,
    notes: Option<String>,
    is_public: bool,
    is_favorite: bool,
    image_path: Option<String>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct MixFlavorRow {
    id: i64,
    name: String,
    box_image_path: Option<String>,
    ratio_percent: Option<f64>,
    grams: Option<f64>,
    brand_id: i64,
    price_yen: Option<f64>,
    capacity_grams: Option<f64>,
}

/// 原価の内訳1行。
struct CostLine {
    name: String,
    unit: Option<UnitPrice>,
    cost: Option<String>,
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
    viewer: Viewer,
    id: i64,
    name: String,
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
    is_public: bool,
    is_favorite: bool,
    image_path: Option<String>,
    /// 原価。共有画面では出さない。
    cost: Option<MixCost>,
    cost_lines: Vec<CostLine>,
    groups: Vec<Choice>,
}

pub(super) async fn show(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(IdPath { id }): Path<IdPath>,
) -> Result<Response, AppError> {
    if !can_view_mix(&mut viewer, &state, id).await? {
        return Ok(back_to(&viewer, "/mixes"));
    }
    let mix = sqlx::query_as::<_, MixDetailRow>(
        "SELECT id, name, notes, is_public, is_favorite, image_path FROM mixes WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await?;

    let flavors = sqlx::query_as::<_, MixFlavorRow>(
        "SELECT f.id, f.name, f.box_image_path, mf.ratio_percent, mf.grams,
                f.brand_id, f.price_yen, f.capacity_grams
         FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
         WHERE mf.mix_id = ? ORDER BY mf.rowid",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;

    let (avg_rating, rating_count): (Option<f64>, i64) =
        sqlx::query_as("SELECT AVG(rating), COUNT(*) FROM mix_ratings WHERE mix_id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await?;

    let your_rating: Option<i64> = sqlx::query_as::<_, (i64,)>(
        "SELECT rating FROM mix_ratings WHERE mix_id = ? AND user_id = ?",
    )
    .bind(id)
    .bind(viewer.user_id())
    .fetch_optional(&state.db)
    .await?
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

    // コメントは、ログインしている人にだけ見せる。
    let comment_rows = sqlx::query_as::<_, CommentRow>(
        "SELECT c.id, c.user_id, u.display_name, c.body, c.visible_to_others
         FROM mix_comments c JOIN users u ON u.id = c.user_id
         WHERE c.mix_id = ? AND ? AND (c.visible_to_others = 1 OR c.user_id = ?)
         ORDER BY c.created_at",
    )
    .bind(id)
    .bind(viewer.logged_in())
    .bind(viewer.user_id())
    .fetch_all(&state.db)
    .await?;

    let comments = comment_rows
        .into_iter()
        .map(|c| CommentView {
            id: c.id,
            display_name: c.display_name,
            body: c.body,
            is_mine: c.user_id == viewer.user_id(),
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
    .await?;
    let (today,): (String,) = sqlx::query_as("SELECT date('now', '+9 hours')")
        .fetch_one(&state.db)
        .await?;

    let groups = mix_groups::choices_for_mix(&state, viewer.ledger.id, id).await?;
    let mut cost = None;
    let mut cost_lines = Vec::new();
    if viewer.can_edit() {
        let book = PriceBook::load(&state, viewer.ledger.id).await?;
        let portions: Vec<Portion> = flavors
            .iter()
            .map(|f| Portion {
                ratio_percent: f.ratio_percent,
                grams: f.grams,
                unit: book.unit_price(f.brand_id, f.price_yen, f.capacity_grams),
            })
            .collect();
        cost = mix_cost(&portions);
        if let Some(c) = &cost {
            cost_lines = flavors
                .iter()
                .zip(&portions)
                .zip(&c.costs)
                .map(|((f, p), cost)| CostLine {
                    name: f.name.clone(),
                    unit: p.unit,
                    cost: cost.map(crate::pricing::yen),
                })
                .collect();
        }
    }
    Ok(MixShowTemplate {
        cost,
        cost_lines,
        viewer,
        id: mix.id,
        name: mix.name,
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
        is_public: mix.is_public,
        is_favorite: mix.is_favorite,
        image_path: mix.image_path,
        groups,
    }
    .into_response())
}

/// 共有画面では、公開しているミックスだけを見せる。
async fn can_view_mix(viewer: &mut Viewer, state: &AppState, id: i64) -> Result<bool, sqlx::Error> {
    if !viewer.enter_item(state, FIND_LEDGER, id).await? {
        return Ok(false);
    }
    if viewer.can_edit() {
        return Ok(true);
    }
    let (is_public,): (bool,) = sqlx::query_as("SELECT is_public FROM mixes WHERE id = ?")
        .bind(id)
        .fetch_one(&state.db)
        .await?;
    Ok(is_public)
}

#[derive(Deserialize)]
pub struct RatingForm {
    rating: i64,
}

pub(super) async fn update_rating(
    current_user: CurrentUser,
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(IdPath { id }): Path<IdPath>,
    Form(form): Form<RatingForm>,
) -> Result<Response, AppError> {
    if !(1..=5).contains(&form.rating) {
        return Ok(Redirect::to(&format!("{}/mixes/{id}", viewer.base())).into_response());
    }
    if !can_view_mix(&mut viewer, &state, id).await? {
        return Ok(back_to(&viewer, "/mixes"));
    }
    sqlx::query(
        "INSERT INTO mix_ratings (mix_id, user_id, rating) VALUES (?, ?, ?)
         ON CONFLICT(mix_id, user_id) DO UPDATE SET rating = excluded.rating, updated_at = datetime('now')",
    )
    .bind(id)
    .bind(current_user.id)
    .bind(form.rating)
    .execute(&state.db)
    .await?;
    Ok(Redirect::to(&format!("{}/mixes/{id}", viewer.base())).into_response())
}

#[derive(Deserialize)]
pub struct NotesForm {
    notes: String,
}

async fn update_notes(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<NotesForm>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/mixes"));
    }
    sqlx::query("UPDATE mixes SET notes = ?, updated_at = datetime('now') WHERE id = ?")
        .bind(form.notes)
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Redirect::to(&format!("{}/mixes/{id}", viewer.base())).into_response())
}

#[derive(Deserialize)]
pub struct VisibilityForm {
    #[serde(default)]
    is_public: Option<String>,
}

async fn update_visibility(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<VisibilityForm>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/mixes"));
    }
    let _ =
        sqlx::query("UPDATE mixes SET is_public = ?, updated_at = datetime('now') WHERE id = ?")
            .bind(form.is_public.as_deref() == Some("1"))
            .bind(id)
            .execute(&state.db)
            .await;
    Ok(Redirect::to(&format!("{}/mixes/{id}", viewer.base())).into_response())
}

#[derive(Deserialize)]
pub struct ConsumeForm {
    #[serde(default)]
    made_on: String,
}

/// 「作った」操作: 日付を履歴に残し、レシピの各フレーバーのグラム数を、容量(capacity_grams)が
/// 設定されているフレーバーに限って在庫（remaining_percent）から差し引く。
async fn consume(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<ConsumeForm>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/mixes"));
    }
    record_make(&state, id, &form.made_on).await?;
    Ok(Redirect::to(&format!("{}/mixes/{id}", viewer.base())).into_response())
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
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path((id, log_id)): Path<(i64, i64)>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/mixes"));
    }
    revert_make(&state, id, log_id).await?;
    Ok(Redirect::to(&format!("{}/mixes/{id}", viewer.base())).into_response())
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

pub(super) async fn create_comment(
    current_user: CurrentUser,
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(IdPath { id }): Path<IdPath>,
    Form(form): Form<CommentForm>,
) -> Result<Response, AppError> {
    let body = form.body.trim().to_string();
    if body.is_empty() {
        return Ok(Redirect::to(&format!("{}/mixes/{id}", viewer.base())).into_response());
    }
    if !can_view_mix(&mut viewer, &state, id).await? {
        return Ok(back_to(&viewer, "/mixes"));
    }
    let visible = form.visible_to_others.is_some();
    sqlx::query(
        "INSERT INTO mix_comments (mix_id, user_id, body, visible_to_others) VALUES (?, ?, ?, ?)",
    )
    .bind(id)
    .bind(current_user.id)
    .bind(&body)
    .bind(visible)
    .execute(&state.db)
    .await?;
    Ok(Redirect::to(&format!("{}/mixes/{id}", viewer.base())).into_response())
}

#[derive(Deserialize)]
pub struct CommentPath {
    id: i64,
    comment_id: i64,
}

pub(super) async fn delete_comment(
    current_user: CurrentUser,
    viewer: Viewer,
    State(state): State<AppState>,
    Path(CommentPath { id, comment_id }): Path<CommentPath>,
) -> Result<Response, AppError> {
    sqlx::query("DELETE FROM mix_comments WHERE id = ? AND mix_id = ? AND user_id = ?")
        .bind(comment_id)
        .bind(id)
        .bind(current_user.id)
        .execute(&state.db)
        .await?;
    Ok(Redirect::to(&format!("{}/mixes/{id}", viewer.base())).into_response())
}
