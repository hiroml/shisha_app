use crate::access::{back_to, IdPath, Viewer};
use crate::auth::CurrentUser;
use crate::error::{is_unique_violation, AppError};
use crate::image_upload::save_uploaded_image;
use crate::ledger::LedgerOption;
use crate::models::{empty_string_as_none, none_if_empty, remaining_band, FlavorKind};
use crate::pricing::{PriceBook, UnitPrice};
use crate::state::AppState;
use crate::taste_category;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{OriginalUri, Path, Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use sqlx::AssertSqlSafe;

/// `kind=` または `kind=blonde,dark` のようなコンマ区切り文字列を Vec<String> にデシリアライズする。
fn kinds_from_str<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s = String::deserialize(deserializer).unwrap_or_default();
    if s.is_empty() {
        Ok(vec![])
    } else {
        Ok(s.split(',').map(|k| k.trim().to_string()).collect())
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/flavors", get(list).post(create))
        .route("/flavors/new", get(new_form))
        .route("/flavors/{id}", get(show))
        .route("/flavors/{id}/remaining", post(update_remaining))
        .route("/flavors/{id}/rating", post(update_rating))
        .route("/flavors/{id}/mark", post(update_mark))
        .route("/flavors/{id}/notes", post(update_notes))
        .route("/flavors/{id}/edit", get(edit_form).post(update_details))
        .route("/flavors/{id}/delete", post(delete))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct FlavorListItem {
    id: i64,
    name: String,
    box_image_path: Option<String>,
    flavor_kind: String,
    remaining_percent: f64,
    brand_name: String,
    taste_names: Option<String>,
    mark: String,
}

impl FlavorListItem {
    fn kind_label(&self) -> &'static str {
        FlavorKind::from_str_opt(&self.flavor_kind)
            .map(|k| k.label_ja())
            .unwrap_or("-")
    }

    fn remaining_percent_rounded(&self) -> i64 {
        self.remaining_percent.round() as i64
    }

    fn remaining_band(&self) -> &'static str {
        remaining_band(self.remaining_percent)
    }
}

#[derive(Debug, Deserialize)]
pub struct FlavorSearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default, deserialize_with = "kinds_from_str")]
    kind: Vec<String>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    taste_category_id: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    brand_id: Option<i64>,
    #[serde(default)]
    sort: String,
    #[serde(default)]
    dir: String,
    #[serde(default)]
    mark: String,
}

struct SortLink {
    label: &'static str,
    href: String,
    active: bool,
}

struct MarkLink {
    value: &'static str,
    label: &'static str,
    href: String,
    active: bool,
}

struct KindFilterLink {
    value: &'static str,
    label: &'static str,
    href: String,
    selected: bool,
}

/// 目印での絞り込み。先頭（絞り込みなし）が既定。
const MARKS: [(&str, &str); 4] = [
    ("", "すべて"),
    ("favorite", "お気に入り"),
    ("dislike", "苦手"),
    ("none", "目印なし"),
];

/// 並び順の選択肢（キー、表示名、並べ替えに使う式）。先頭が既定。
const SORTS: [(&str, &str, &str); 6] = [
    ("name", "名前", "f.name COLLATE NOCASE"),
    ("brand", "ブランド", "b.name COLLATE NOCASE"),
    (
        "taste",
        "味の系統",
        "(SELECT MIN(tc.sort_order * 1000000 + tc.id) FROM flavor_taste_categories ftc
          JOIN taste_categories tc ON tc.id = ftc.taste_category_id WHERE ftc.flavor_id = f.id)",
    ),
    (
        "kind",
        "種類",
        "CASE f.flavor_kind WHEN 'blonde' THEN 1 WHEN 'dark' THEN 2 WHEN 'cigar' THEN 3 ELSE 4 END",
    ),
    ("remaining", "残量", "f.remaining_percent"),
    ("created", "登録日", "f.created_at"),
];

struct KindOption {
    value: &'static str,
    label: &'static str,
    selected: bool,
}

struct TasteTagFilterOption {
    value: i64,
    label: String,
    selected: bool,
}

struct BrandFilterOption {
    id: i64,
    name: String,
    selected: bool,
}

/// 一覧の区切り。ブランド順のときだけ、ブランドごとに見出しを付ける。
struct FlavorSection {
    brand: Option<String>,
    flavors: Vec<FlavorListItem>,
}

fn into_sections(flavors: Vec<FlavorListItem>, by_brand: bool) -> Vec<FlavorSection> {
    let mut sections: Vec<FlavorSection> = Vec::new();
    for flavor in flavors {
        let brand = by_brand.then(|| flavor.brand_name.clone());
        match sections.last_mut() {
            Some(section) if section.brand == brand => section.flavors.push(flavor),
            _ => sections.push(FlavorSection {
                brand,
                flavors: vec![flavor],
            }),
        }
    }
    sections
}

#[derive(Template, WebTemplate)]
#[template(path = "flavors_list.html")]
struct FlavorsListTemplate {
    viewer: Viewer,
    flavor_count: usize,
    sections: Vec<FlavorSection>,
    q: String,
    kind_options: Vec<KindOption>,
    taste_tag_options: Vec<TasteTagFilterOption>,
    brand_options: Vec<BrandFilterOption>,
    sort: &'static str,
    descending: bool,
    sort_links: Vec<SortLink>,
    mark: &'static str,
    mark_links: Vec<MarkLink>,
    kind_links: Vec<KindFilterLink>,
    kind_clear_href: String,
    no_kind_filter: bool,
    current_url: String,
    ledgers: Vec<LedgerOption>,
    ledger_switch_redirect: &'static str,
}

pub(super) async fn list(
    viewer: Viewer,
    State(state): State<AppState>,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<FlavorSearchQuery>,
) -> Result<Response, AppError> {
    let like = format!("%{}%", query.q.trim());
    let q_trim = query.q.trim().to_string();

    // 有効な種類のみ受け付ける（固定値なのでSQL埋め込み安全）。
    const VALID_KINDS: [&str; 4] = ["blonde", "dark", "cigar", "non_nicotine"];
    let selected_kinds: Vec<&str> = query
        .kind
        .iter()
        .filter_map(|k| VALID_KINDS.iter().copied().find(|&v| v == k.as_str()))
        .collect();
    let kind_clause = if selected_kinds.is_empty() {
        "1=1".to_string()
    } else {
        let quoted: Vec<String> = selected_kinds.iter().map(|k| format!("'{k}'")).collect();
        format!("f.flavor_kind IN ({})", quoted.join(","))
    };

    let (mark, _) = MARKS
        .into_iter()
        .find(|(value, _)| *value == query.mark)
        .unwrap_or(MARKS[0]);
    let (sort, _, column) = SORTS
        .into_iter()
        .find(|(key, ..)| *key == query.sort)
        .unwrap_or(SORTS[0]);
    let descending = query.dir == "desc";
    let dir = if descending { "DESC" } else { "ASC" };

    // ブランド順はブランドの種別（ブロンド→ダーク→シガー→ノンニコチン）→ブランド名 で並べる。
    let order_by = if sort == "brand" {
        format!(
            "CASE b.primary_kind WHEN 'blonde' THEN 1 WHEN 'dark' THEN 2 WHEN 'cigar' THEN 3 ELSE 4 END {dir}, \
             b.name COLLATE NOCASE {dir}, f.name COLLATE NOCASE, f.id"
        )
    } else {
        format!("{column} {dir} NULLS LAST, f.name COLLATE NOCASE, f.id")
    };

    // 埋め込むのは固定文字列（`SORTS`・`dir`・`kind_clause`）のみ。
    let sql = format!(
        "SELECT f.id, f.name, f.box_image_path, f.flavor_kind, f.remaining_percent, f.mark, b.name AS brand_name,
                (SELECT GROUP_CONCAT(name, '・') FROM (
                   SELECT tc.name FROM flavor_taste_categories ftc
                   JOIN taste_categories tc ON tc.id = ftc.taste_category_id
                   WHERE ftc.flavor_id = f.id ORDER BY tc.sort_order, tc.id)) AS taste_names
         FROM flavors f
         JOIN brands b ON b.id = f.brand_id
         WHERE f.ledger_id = ?
           AND (? = '' OR f.name LIKE ? OR b.name LIKE ? OR (? AND f.notes LIKE ?) OR f.reading LIKE ? OR b.reading LIKE ?)
           AND {kind_clause}
           AND (? IS NULL OR f.brand_id = ?)
           AND (? IS NULL OR EXISTS (
                 SELECT 1 FROM flavor_taste_categories ftc WHERE ftc.flavor_id = f.id AND ftc.taste_category_id = ?))
           AND CASE ? WHEN '' THEN 1 WHEN 'none' THEN f.mark = '' ELSE f.mark = ? END
         ORDER BY {order_by}"
    );
    let flavors = sqlx::query_as::<_, FlavorListItem>(AssertSqlSafe(sql))
        .bind(viewer.ledger.id)
        .bind(&q_trim)
        .bind(&like)
        .bind(&like)
        .bind(viewer.logged_in())
        .bind(&like)
        .bind(&like)
        .bind(&like)
        .bind(query.brand_id)
        .bind(query.brand_id)
        .bind(query.taste_category_id)
        .bind(query.taste_category_id)
        .bind(mark)
        .bind(mark)
        .fetch_all(&state.db)
        .await?;

    let kind_options = FlavorKind::all()
        .into_iter()
        .map(|k| KindOption {
            value: k.as_str(),
            label: k.label_ja(),
            selected: selected_kinds.contains(&k.as_str()),
        })
        .collect();

    let taste_tag_options = taste_category::list_for_ledger(&state, viewer.ledger.id)
        .await?
        .into_iter()
        .map(|t| TasteTagFilterOption {
            selected: Some(t.id) == query.taste_category_id,
            value: t.id,
            label: t.name,
        })
        .collect();

    let brand_options = sqlx::query_as::<_, BrandRow>(
        "SELECT id, name FROM brands WHERE ledger_id = ? ORDER BY name",
    )
    .bind(viewer.ledger.id)
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(|b| BrandFilterOption {
        selected: Some(b.id) == query.brand_id,
        id: b.id,
        name: b.name,
    })
    .collect();

    let id_text = |id: Option<i64>| id.map(|v| v.to_string()).unwrap_or_default();
    // kind パラメータを含まないベースURL（種類フィルターリンク構築用）。
    let base_url_no_kind = format!(
        "{}&taste_category_id={}&brand_id={}",
        viewer.filter_url("/flavors", "q", &query.q),
        id_text(query.taste_category_id),
        id_text(query.brand_id),
    );
    // コンマ区切りで kind=blonde,dark のように渡す。
    let kind_param = selected_kinds.join(",");
    let kinds_qs = if kind_param.is_empty() {
        String::new()
    } else {
        format!("&kind={}", urlencoding::encode(&kind_param))
    };
    let base_url = format!("{base_url_no_kind}{kinds_qs}");
    let kind_clear_href = format!(
        "{base_url_no_kind}&sort={sort}&dir={}&mark={mark}",
        dir.to_lowercase()
    );
    let kind_links = FlavorKind::all()
        .into_iter()
        .map(|k| {
            let kind_str = k.as_str();
            let is_selected = selected_kinds.contains(&kind_str);
            let new_kinds: Vec<&str> = if is_selected {
                selected_kinds
                    .iter()
                    .copied()
                    .filter(|&s| s != kind_str)
                    .collect()
            } else {
                let mut v = selected_kinds.clone();
                v.push(kind_str);
                v
            };
            let new_kind_qs = if new_kinds.is_empty() {
                String::new()
            } else {
                format!("&kind={}", urlencoding::encode(&new_kinds.join(",")))
            };
            KindFilterLink {
                value: kind_str,
                label: k.label_ja(),
                href: format!(
                    "{base_url_no_kind}{new_kind_qs}&sort={sort}&dir={}&mark={mark}",
                    dir.to_lowercase()
                ),
                selected: is_selected,
            }
        })
        .collect();
    let mark_links = MARKS
        .into_iter()
        .map(|(value, label)| MarkLink {
            value,
            label,
            href: format!(
                "{base_url}&sort={sort}&dir={}&mark={value}",
                dir.to_lowercase()
            ),
            active: value == mark,
        })
        .collect();
    let sort_links = SORTS
        .into_iter()
        .map(|(key, label, _)| {
            let active = key == sort;
            // 選択中の項目をもう一度押すと逆順になる。登録日だけは新しい順から始める。
            let desc = if active {
                !descending
            } else {
                key == "created"
            };
            let dir = if desc { "desc" } else { "asc" };
            SortLink {
                label,
                href: format!("{base_url}&mark={mark}&sort={key}&dir={dir}"),
                active,
            }
        })
        .collect();

    Ok(FlavorsListTemplate {
        mark,
        mark_links,
        kind_links,
        kind_clear_href,
        no_kind_filter: selected_kinds.is_empty(),
        current_url: uri.to_string(),
        sort,
        descending,
        sort_links,
        ledgers: viewer.ledgers(&state).await?,
        viewer,
        flavor_count: flavors.len(),
        sections: into_sections(flavors, sort == "brand"),
        q: query.q,
        kind_options,
        taste_tag_options,
        brand_options,
        ledger_switch_redirect: "/flavors",
    }
    .into_response())
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct BrandRow {
    id: i64,
    name: String,
}

#[derive(sqlx::FromRow)]
struct SelectedBrandInfo {
    id: i64,
    name: String,
    logo_image_path: Option<String>,
}

struct KindFormOption {
    value: &'static str,
    label: &'static str,
    selected: bool,
}

struct TasteTagOption {
    value: i64,
    label: String,
    selected: bool,
}

#[derive(Debug, Deserialize)]
pub struct NewFlavorQuery {
    #[serde(default, deserialize_with = "empty_string_as_none")]
    brand_id: Option<i64>,
}

/// 内容量や値段。未入力や不正な値は`None`。
fn parse_positive(text: &str) -> Option<f64> {
    text.trim()
        .parse()
        .ok()
        .filter(|g: &f64| g.is_finite() && *g > 0.0)
}

#[derive(Default)]
struct FlavorFormInput {
    name: String,
    reading: String,
    new_brand_name: String,
    capacity_grams: String,
    price_yen: String,
    brand_id: Option<i64>,
    flavor_kind: String,
    taste_tags: Vec<i64>,
}

#[derive(Template, WebTemplate)]
#[template(path = "flavor_new.html")]
struct FlavorNewTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    error: Option<String>,
    name: String,
    reading: String,
    new_brand_name: String,
    capacity_grams: String,
    price_yen: String,
    selected_brand: Option<SelectedBrandInfo>,
    kind_options: Vec<KindFormOption>,
    taste_tag_options: Vec<TasteTagOption>,
}

/// 指定されたブランドの台帳を開く。編集できないブランドなら`None`。
async fn load_selected_brand(
    viewer: &mut Viewer,
    state: &AppState,
    brand_id: Option<i64>,
) -> Result<Option<SelectedBrandInfo>, sqlx::Error> {
    const FIND: &str = "SELECT ledger_id FROM brands WHERE id = ?";
    let Some(brand_id) = brand_id else {
        return Ok(None);
    };
    if !viewer.enter_item(state, FIND, brand_id).await? {
        return Ok(None);
    }
    sqlx::query_as("SELECT id, name, logo_image_path FROM brands WHERE id = ?")
        .bind(brand_id)
        .fetch_optional(&state.db)
        .await
}

fn kind_form_options(selected_kind: &str) -> Vec<KindFormOption> {
    FlavorKind::all()
        .into_iter()
        .map(|k| KindFormOption {
            value: k.as_str(),
            label: k.label_ja(),
            selected: selected_kind == k.as_str(),
        })
        .collect()
}

async fn taste_tag_form_options(
    state: &AppState,
    ledger_id: i64,
    selected_ids: &[i64],
) -> Result<Vec<TasteTagOption>, sqlx::Error> {
    Ok(taste_category::list_for_ledger(state, ledger_id)
        .await?
        .into_iter()
        .map(|t| TasteTagOption {
            selected: selected_ids.contains(&t.id),
            value: t.id,
            label: t.name,
        })
        .collect())
}

async fn new_form(
    current_user: CurrentUser,
    viewer: Viewer,
    State(state): State<AppState>,
    Query(query): Query<NewFlavorQuery>,
) -> Result<Response, AppError> {
    let input = FlavorFormInput {
        brand_id: query.brand_id,
        ..Default::default()
    };
    render_new(current_user, viewer, &state, input, None).await
}

async fn render_new(
    current_user: CurrentUser,
    mut viewer: Viewer,
    state: &AppState,
    input: FlavorFormInput,
    error: Option<String>,
) -> Result<Response, AppError> {
    let selected_brand = load_selected_brand(&mut viewer, state, input.brand_id).await?;
    Ok(FlavorNewTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        error,
        name: input.name,
        reading: input.reading,
        new_brand_name: input.new_brand_name,
        capacity_grams: input.capacity_grams,
        price_yen: input.price_yen,
        selected_brand,
        kind_options: kind_form_options(&input.flavor_kind),
        taste_tag_options: taste_tag_form_options(state, viewer.ledger.id, &input.taste_tags)
            .await?,
    }
    .into_response())
}

/// 入力されたブランドのIDを返し、そのブランドの台帳を開く
/// （フレーバーは、選択・新規作成したブランドと同じ台帳に属する）。
async fn resolve_brand(
    viewer: &mut Viewer,
    state: &AppState,
    input: &FlavorFormInput,
) -> Result<Result<i64, String>, sqlx::Error> {
    let name = input.new_brand_name.trim();
    if name.is_empty() {
        if input.brand_id.is_none() {
            let message = "ブランドを選択するか、新しいブランド名を入力してください。";
            return Ok(Err(message.to_string()));
        }
        let brand = load_selected_brand(viewer, state, input.brand_id).await?;
        return Ok(brand
            .map(|b| b.id)
            .ok_or_else(|| "選択したブランドが見つかりません。".to_string()));
    }

    let existing: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM brands WHERE ledger_id = ? AND name = ?")
            .bind(viewer.ledger.id)
            .bind(name)
            .fetch_optional(&state.db)
            .await?;
    if let Some((id,)) = existing {
        return Ok(Ok(id));
    }
    let result =
        sqlx::query("INSERT INTO brands (owner_user_id, ledger_id, name) VALUES (?, ?, ?)")
            .bind(viewer.ledger.owner_user_id)
            .bind(viewer.ledger.id)
            .bind(name)
            .execute(&state.db)
            .await;
    match result {
        Ok(res) => {
            crate::brand_templates::fill_missing_logos(&state.db, &state.upload_dir).await;
            Ok(Ok(res.last_insert_rowid()))
        }
        Err(e) if is_unique_violation(&e) => Ok(Err(
            "そのブランドは、同じ持ち主の別の台帳に登録されています。".to_string(),
        )),
        Err(e) => Err(e),
    }
}

/// 味の系統を付け直す。別の台帳の系統は無視する。
async fn save_taste_tags(
    db: &mut sqlx::SqliteConnection,
    flavor_id: i64,
    tags: &[i64],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM flavor_taste_categories WHERE flavor_id = ?")
        .bind(flavor_id)
        .execute(&mut *db)
        .await?;
    for tag_id in tags {
        sqlx::query(
            "INSERT OR IGNORE INTO flavor_taste_categories (flavor_id, taste_category_id)
             SELECT f.id, t.id FROM flavors f JOIN taste_categories t ON t.ledger_id = f.ledger_id
             WHERE f.id = ? AND t.id = ?",
        )
        .bind(flavor_id)
        .bind(tag_id)
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}

const SAME_NAME: &str = "そのブランドに同名のフレーバーが既に登録されています。";
const BAD_CAPACITY: &str = "内容量は0より大きい数字で入力してください。";
const BAD_PRICE: &str = "値段は0より大きい数字で入力してください。";
const PRICE_NEEDS_CAPACITY: &str =
    "値段を入力するときは、内容量も入力してください（1gあたりの単価を計算するため）。";

/// 登録・編集フォームの中身。
#[derive(Default)]
struct FlavorForm {
    input: FlavorFormInput,
    image_path: Option<String>,
    remove_image: bool,
    upload_error: Option<String>,
}

async fn read_form(mut multipart: axum::extract::Multipart, upload_dir: &str) -> FlavorForm {
    let mut form = FlavorForm::default();
    let input = &mut form.input;
    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or_default().to_string();
        if name == "box_image" {
            match save_uploaded_image(field, upload_dir, "flavors").await {
                Ok(uploaded) => form.image_path = uploaded.map(|u| u.relative_path),
                Err(e) => form.upload_error = Some(e),
            }
            continue;
        }
        let text = field.text().await.unwrap_or_default().trim().to_string();
        match name.as_str() {
            "name" => input.name = text,
            "reading" => input.reading = text,
            "brand_id" => input.brand_id = text.parse().ok(),
            "new_brand_name" => input.new_brand_name = text,
            "capacity_grams" => input.capacity_grams = text,
            "price_yen" => input.price_yen = text,
            "flavor_kind" => input.flavor_kind = text,
            "taste_tags" => input.taste_tags.extend(text.parse::<i64>()),
            "remove_image" => form.remove_image = true,
            _ => {}
        }
    }
    form
}

/// 入力の誤りを調べ、問題がなければ種類・内容量・値段を返す。
fn validate(form: &FlavorForm) -> Result<(FlavorKind, Option<f64>, Option<f64>), String> {
    if form.input.name.is_empty() {
        return Err("フレーバー名を入力してください。".to_string());
    }
    let kind = FlavorKind::from_str_opt(&form.input.flavor_kind)
        .ok_or_else(|| "種類を選択してください。".to_string())?;
    let capacity = parse_positive(&form.input.capacity_grams);
    if capacity.is_none() && !form.input.capacity_grams.is_empty() {
        return Err(BAD_CAPACITY.to_string());
    }
    let price = parse_positive(&form.input.price_yen);
    if price.is_none() && !form.input.price_yen.is_empty() {
        return Err(BAD_PRICE.to_string());
    }
    if price.is_some() && capacity.is_none() {
        return Err(PRICE_NEEDS_CAPACITY.to_string());
    }
    match &form.upload_error {
        Some(e) => Err(e.clone()),
        None => Ok((kind, capacity, price)),
    }
}

async fn create(
    current_user: CurrentUser,
    mut viewer: Viewer,
    State(state): State<AppState>,
    multipart: axum::extract::Multipart,
) -> Result<Response, AppError> {
    let form = read_form(multipart, &state.upload_dir).await;
    let (kind, capacity, price) = match validate(&form) {
        Ok(values) => values,
        Err(e) => return render_new(current_user, viewer, &state, form.input, Some(e)).await,
    };
    let brand_id = match resolve_brand(&mut viewer, &state, &form.input).await? {
        Ok(id) => id,
        Err(e) => return render_new(current_user, viewer, &state, form.input, Some(e)).await,
    };

    let mut tx = state.db.begin().await?;
    let result = sqlx::query(
        "INSERT INTO flavors (owner_user_id, ledger_id, brand_id, name, box_image_path, flavor_kind, reading, capacity_grams, price_yen) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(viewer.ledger.owner_user_id)
    .bind(viewer.ledger.id)
    .bind(brand_id)
    .bind(&form.input.name)
    .bind(&form.image_path)
    .bind(kind.as_str())
    .bind(none_if_empty(&form.input.reading))
    .bind(capacity)
    .bind(price)
    .execute(&mut *tx)
    .await;
    let flavor_id = match result {
        Err(e) if is_unique_violation(&e) => {
            drop(tx);
            let error = Some(SAME_NAME.to_string());
            return render_new(current_user, viewer, &state, form.input, error).await;
        }
        result => result?.last_insert_rowid(),
    };
    save_taste_tags(&mut tx, flavor_id, &form.input.taste_tags).await?;
    tx.commit().await?;
    Ok(Redirect::to(&format!("/flavors/{flavor_id}")).into_response())
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct FlavorDetailRow {
    id: i64,
    brand_id: i64,
    name: String,
    box_image_path: Option<String>,
    flavor_kind: String,
    remaining_percent: f64,
    notes: Option<String>,
    reading: Option<String>,
    capacity_grams: Option<f64>,
    price_yen: Option<f64>,
    mark: String,
}

#[derive(Debug, Deserialize)]
pub struct ShowQuery {
    #[serde(default = "default_tab")]
    tab: String,
}

fn default_tab() -> String {
    "info".to_string()
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct MixUsage {
    id: i64,
    name: String,
    ratio_percent: Option<f64>,
}

#[derive(Template, WebTemplate)]
#[template(path = "flavor_show.html")]
struct FlavorShowTemplate {
    viewer: Viewer,
    unit_price: Option<UnitPrice>,
    id: i64,
    mark: String,
    name: String,
    brand_id: i64,
    brand_name: String,
    box_image_path: Option<String>,
    reading: Option<String>,
    kind_label: &'static str,
    remaining_percent: f64,
    remaining_percent_rounded: i64,
    remaining_band: &'static str,
    avg_rating: Option<f64>,
    rating_count: i64,
    avg_star_filled: [bool; 5],
    your_star_filled: [bool; 5],
    notes: String,
    taste_tag_labels: Vec<String>,
    mixes: Vec<MixUsage>,
    capacity_grams_rounded: Option<i64>,
    remaining_grams_rounded: i64,
    tab_info: bool,
    tab_rating: bool,
    tab_mix: bool,
    active_tab_index: i32,
}

const FIND_LEDGER: &str = "SELECT ledger_id FROM flavors WHERE id = ?";

pub(super) async fn show(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(IdPath { id }): Path<IdPath>,
    Query(query): Query<ShowQuery>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/flavors"));
    }
    let flavor = sqlx::query_as::<_, FlavorDetailRow>(
        "SELECT id, brand_id, name, box_image_path, flavor_kind, remaining_percent, notes, reading, capacity_grams, price_yen, mark
         FROM flavors WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await?;

    let (brand_name,) = sqlx::query_as::<_, (String,)>("SELECT name FROM brands WHERE id = ?")
        .bind(flavor.brand_id)
        .fetch_one(&state.db)
        .await?;

    let taste_tag_labels: Vec<String> = sqlx::query_as::<_, (String,)>(
        "SELECT tc.name FROM flavor_taste_categories ftc
         JOIN taste_categories tc ON tc.id = ftc.taste_category_id
         WHERE ftc.flavor_id = ? ORDER BY tc.sort_order, tc.id",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(|(n,)| n)
    .collect();

    let (avg_rating, rating_count): (Option<f64>, i64) =
        sqlx::query_as("SELECT AVG(rating), COUNT(*) FROM flavor_ratings WHERE flavor_id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await?;

    let your_rating: Option<i64> = sqlx::query_as::<_, (i64,)>(
        "SELECT rating FROM flavor_ratings WHERE flavor_id = ? AND user_id = ?",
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

    let mixes = sqlx::query_as::<_, MixUsage>(
        "SELECT m.id, m.name, mf.ratio_percent
         FROM mix_flavors mf JOIN mixes m ON m.id = mf.mix_id
         WHERE mf.flavor_id = ? AND (m.is_public = 1 OR ?) ORDER BY m.name",
    )
    .bind(id)
    .bind(viewer.can_edit())
    .fetch_all(&state.db)
    .await?;

    let tab = query.tab;
    let active_tab_index = match tab.as_str() {
        "rating" => 1,
        "mix" => 2,
        _ => 0,
    };

    let capacity_grams_rounded = flavor.capacity_grams.map(|c| c.round() as i64);
    let remaining_grams_rounded = flavor
        .capacity_grams
        .map(|c| (c * flavor.remaining_percent / 100.0).round() as i64)
        .unwrap_or(0);

    let unit_price = PriceBook::load(&state, viewer.ledger.id).await?.unit_price(
        flavor.brand_id,
        flavor.price_yen,
        flavor.capacity_grams,
    );
    Ok(FlavorShowTemplate {
        viewer,
        unit_price,
        id: flavor.id,
        mark: flavor.mark,
        name: flavor.name,
        brand_id: flavor.brand_id,
        brand_name,
        box_image_path: flavor.box_image_path,
        reading: flavor.reading,
        kind_label: FlavorKind::from_str_opt(&flavor.flavor_kind)
            .map(|k| k.label_ja())
            .unwrap_or("-"),
        remaining_percent: flavor.remaining_percent,
        remaining_percent_rounded: flavor.remaining_percent.round() as i64,
        remaining_band: remaining_band(flavor.remaining_percent),
        avg_rating,
        rating_count,
        avg_star_filled,
        your_star_filled,
        notes: flavor.notes.unwrap_or_default(),
        taste_tag_labels,
        mixes,
        capacity_grams_rounded,
        remaining_grams_rounded,
        tab_info: tab == "info",
        tab_rating: tab == "rating",
        tab_mix: tab == "mix",
        active_tab_index,
    }
    .into_response())
}

#[derive(Deserialize)]
pub struct RemainingForm {
    percent: f64,
}

async fn update_remaining(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<RemainingForm>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? || !(0.0..=100.0).contains(&form.percent)
    {
        return Ok(back_to(&viewer, "/flavors"));
    }
    sqlx::query(
        "UPDATE flavors SET remaining_percent = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(form.percent)
    .bind(id)
    .execute(&state.db)
    .await?;
    Ok(Redirect::to(&format!("/flavors/{id}?tab=info")).into_response())
}

#[derive(Deserialize)]
struct MarkForm {
    #[serde(default)]
    mark: String,
    #[serde(default)]
    redirect_to: String,
}

/// お気に入りと苦手は、どちらか一方だけ付く。空なら外す。
async fn update_mark(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<MarkForm>,
) -> Result<Response, AppError> {
    let valid = ["", "favorite", "dislike"].contains(&form.mark.as_str());
    if !valid || !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/flavors"));
    }
    sqlx::query("UPDATE flavors SET mark = ? WHERE id = ?")
        .bind(&form.mark)
        .bind(id)
        .execute(&state.db)
        .await?;
    // 押した画面（絞り込み中の一覧など）に戻す。
    let target = Some(form.redirect_to)
        .filter(|p| p == "/flavors" || p.starts_with("/flavors?"))
        .unwrap_or_else(|| format!("/flavors/{id}"));
    Ok(Redirect::to(&target).into_response())
}

#[derive(Deserialize)]
pub struct RatingForm {
    rating: i64,
}

pub(super) async fn update_rating(
    user: CurrentUser,
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(IdPath { id }): Path<IdPath>,
    Form(form): Form<RatingForm>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/flavors"));
    }
    if (1..=5).contains(&form.rating) {
        sqlx::query(
            "INSERT INTO flavor_ratings (flavor_id, user_id, rating) VALUES (?, ?, ?)
             ON CONFLICT(flavor_id, user_id) DO UPDATE SET rating = excluded.rating, updated_at = datetime('now')",
        )
        .bind(id)
        .bind(user.id)
        .bind(form.rating)
        .execute(&state.db)
        .await?;
    }
    let url = format!("{}/flavors/{id}?tab=rating", viewer.base());
    Ok(Redirect::to(&url).into_response())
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
        return Ok(back_to(&viewer, "/flavors"));
    }
    sqlx::query("UPDATE flavors SET notes = ?, updated_at = datetime('now') WHERE id = ?")
        .bind(form.notes)
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Redirect::to(&format!("/flavors/{id}?tab=rating")).into_response())
}

#[derive(sqlx::FromRow)]
struct MixLink {
    id: i64,
    name: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "flavor_edit.html")]
struct FlavorEditTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    error: Option<String>,
    id: i64,
    name: String,
    box_image_path: Option<String>,
    reading: String,
    capacity_grams: String,
    price_yen: String,
    kind_options: Vec<KindFormOption>,
    taste_tag_options: Vec<TasteTagOption>,
    /// このフレーバーを使うミックス。残っている間は削除できない。
    used_in: Vec<MixLink>,
}

async fn edit_form(
    current_user: CurrentUser,
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/flavors"));
    }
    type Row = (String, Option<String>, String, Option<f64>, Option<f64>);
    let (name, reading, flavor_kind, capacity, price): Row = sqlx::query_as(
        "SELECT name, reading, flavor_kind, capacity_grams, price_yen FROM flavors WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await?;
    let taste_tags = sqlx::query_as::<_, (i64,)>(
        "SELECT taste_category_id FROM flavor_taste_categories WHERE flavor_id = ?",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(|(t,)| t)
    .collect();
    let input = FlavorFormInput {
        name,
        reading: reading.unwrap_or_default(),
        capacity_grams: capacity.map(|c| c.to_string()).unwrap_or_default(),
        price_yen: price.map(|p| p.to_string()).unwrap_or_default(),
        flavor_kind,
        taste_tags,
        ..Default::default()
    };
    render_edit(current_user, viewer, &state, id, input, None).await
}

async fn render_edit(
    current_user: CurrentUser,
    viewer: Viewer,
    state: &AppState,
    id: i64,
    input: FlavorFormInput,
    error: Option<String>,
) -> Result<Response, AppError> {
    let (box_image_path,): (Option<String>,) =
        sqlx::query_as("SELECT box_image_path FROM flavors WHERE id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await?;
    let used_in = sqlx::query_as(
        "SELECT m.id, m.name FROM mix_flavors mf JOIN mixes m ON m.id = mf.mix_id
         WHERE mf.flavor_id = ? ORDER BY m.name",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(FlavorEditTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        error,
        id,
        name: input.name,
        box_image_path,
        reading: input.reading,
        capacity_grams: input.capacity_grams,
        price_yen: input.price_yen,
        kind_options: kind_form_options(&input.flavor_kind),
        taste_tag_options: taste_tag_form_options(state, viewer.ledger.id, &input.taste_tags)
            .await?,
        used_in,
    }
    .into_response())
}

async fn update_details(
    current_user: CurrentUser,
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    multipart: axum::extract::Multipart,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/flavors"));
    }
    let form = read_form(multipart, &state.upload_dir).await;
    let (kind, capacity, price) = match validate(&form) {
        Ok(values) => values,
        Err(e) => return render_edit(current_user, viewer, &state, id, form.input, Some(e)).await,
    };

    let mut tx = state.db.begin().await?;
    let result = sqlx::query(
        "UPDATE flavors SET name = ?1, reading = ?2, flavor_kind = ?3, capacity_grams = ?4,
                box_image_path = CASE WHEN ?5 THEN ?6 ELSE box_image_path END,
                price_yen = ?8,
                updated_at = datetime('now')
         WHERE id = ?7",
    )
    .bind(&form.input.name)
    .bind(none_if_empty(&form.input.reading))
    .bind(kind.as_str())
    .bind(capacity)
    .bind(form.image_path.is_some() || form.remove_image)
    .bind(&form.image_path)
    .bind(id)
    .bind(price)
    .execute(&mut *tx)
    .await;
    match result {
        Err(e) if is_unique_violation(&e) => {
            drop(tx);
            let error = Some(SAME_NAME.to_string());
            return render_edit(current_user, viewer, &state, id, form.input, error).await;
        }
        result => result?,
    };
    save_taste_tags(&mut tx, id, &form.input.taste_tags).await?;
    tx.commit().await?;
    Ok(Redirect::to(&format!("/flavors/{id}?tab=info")).into_response())
}

/// ミックスで使っているフレーバーは削除しない（レシピと「作った日」の記録が壊れるため）。
async fn delete(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/flavors"));
    }
    let mut tx = state.db.begin().await?;
    save_taste_tags(&mut tx, id, &[]).await?;
    let deleted = sqlx::query(
        "DELETE FROM flavors WHERE id = ?1
           AND NOT EXISTS (SELECT 1 FROM mix_flavors WHERE flavor_id = ?1)",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if deleted.rows_affected() == 0 {
        // 使っているミックスの一覧が出る編集画面へ戻す。
        return Ok(Redirect::to(&format!("/flavors/{id}/edit#delete")).into_response());
    }
    tx.commit().await?;
    Ok(Redirect::to("/flavors").into_response())
}
