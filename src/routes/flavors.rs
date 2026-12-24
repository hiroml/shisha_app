use crate::access;
use crate::auth::CurrentUser;
use crate::image_upload::save_uploaded_image;
use crate::ledger::{self, LedgerOption};
use crate::models::{empty_string_as_none, none_if_empty, remaining_band, FlavorKind};
use crate::state::AppState;
use crate::taste_category;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use tower_sessions::Session;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/flavors", get(list).post(create))
        .route("/flavors/new", get(new_form))
        .route("/flavors/{id}", get(show))
        .route("/flavors/{id}/remaining", post(update_remaining))
        .route("/flavors/{id}/rating", post(update_rating))
        .route("/flavors/{id}/notes", post(update_notes))
        .route("/flavors/{id}/edit", get(edit_form).post(update_details))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct FlavorListItem {
    id: i64,
    name: String,
    box_image_path: Option<String>,
    flavor_kind: String,
    remaining_percent: f64,
    brand_name: String,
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
    #[serde(default)]
    kind: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    taste_category_id: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    brand_id: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    user_id: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    ledger_id: Option<i64>,
}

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

#[derive(Template, WebTemplate)]
#[template(path = "flavors_list.html")]
struct FlavorsListTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    flavors: Vec<FlavorListItem>,
    q: String,
    kind_options: Vec<KindOption>,
    taste_tag_options: Vec<TasteTagFilterOption>,
    brand_options: Vec<BrandFilterOption>,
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
    Query(query): Query<FlavorSearchQuery>,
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

    let like = format!("%{}%", query.q.trim());
    let kind_filter = query.kind.trim().to_string();
    let q_trim = query.q.trim().to_string();

    let flavors = sqlx::query_as::<_, FlavorListItem>(
        "SELECT f.id, f.name, f.box_image_path, f.flavor_kind, f.remaining_percent, b.name AS brand_name
         FROM flavors f
         JOIN brands b ON b.id = f.brand_id
         WHERE f.ledger_id = ?
           AND (? = '' OR f.name LIKE ? OR b.name LIKE ? OR f.notes LIKE ? OR f.reading LIKE ? OR b.reading LIKE ?)
           AND (? = '' OR f.flavor_kind = ?)
           AND (? IS NULL OR f.brand_id = ?)
           AND (? IS NULL OR EXISTS (
                 SELECT 1 FROM flavor_taste_categories ftc WHERE ftc.flavor_id = f.id AND ftc.taste_category_id = ?))
         ORDER BY f.name",
    )
    .bind(target_ledger_id)
    .bind(&q_trim)
    .bind(&like)
    .bind(&like)
    .bind(&like)
    .bind(&like)
    .bind(&like)
    .bind(&kind_filter)
    .bind(&kind_filter)
    .bind(query.brand_id)
    .bind(query.brand_id)
    .bind(query.taste_category_id)
    .bind(query.taste_category_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let kind_options = FlavorKind::all()
        .into_iter()
        .map(|k| KindOption {
            value: k.as_str(),
            label: k.label_ja(),
            selected: kind_filter == k.as_str(),
        })
        .collect();

    let taste_tag_options = taste_category::list_for_ledger(&state, target_ledger_id)
        .await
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
    .bind(target_ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|b| BrandFilterOption {
        selected: Some(b.id) == query.brand_id,
        id: b.id,
        name: b.name,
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

    FlavorsListTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        current_user_is_admin: current_user.is_admin,
        flavors,
        q: query.q,
        kind_options,
        taste_tag_options,
        brand_options,
        owner_display_name,
        target_user_id,
        target_ledger_id,
        ledgers,
        is_own,
        ledger_switch_redirect: "/flavors",
    }
    .into_response()
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct BrandRow {
    id: i64,
    name: String,
}

struct SelectedBrandInfo {
    id: i64,
    name: String,
    logo_image_path: Option<String>,
    ledger_id: i64,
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

/// 満タン時のグラム数。未入力や不正な値は`None`。
fn parse_capacity(text: &str) -> Option<f64> {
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
    selected_brand: Option<SelectedBrandInfo>,
    kind_options: Vec<KindFormOption>,
    taste_tag_options: Vec<TasteTagOption>,
}

async fn load_selected_brand(
    state: &AppState,
    owner_user_id: i64,
    brand_id: Option<i64>,
) -> Option<SelectedBrandInfo> {
    let brand_id = brand_id?;
    sqlx::query_as::<_, (i64, String, Option<String>, i64)>(
        "SELECT id, name, logo_image_path, ledger_id FROM brands WHERE id = ? AND owner_user_id = ?",
    )
    .bind(brand_id)
    .bind(owner_user_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .map(|(id, name, logo_image_path, ledger_id)| SelectedBrandInfo {
        id,
        name,
        logo_image_path,
        ledger_id,
    })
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
) -> Vec<TasteTagOption> {
    taste_category::list_for_ledger(state, ledger_id)
        .await
        .into_iter()
        .map(|t| TasteTagOption {
            selected: selected_ids.contains(&t.id),
            value: t.id,
            label: t.name,
        })
        .collect()
}

async fn new_form(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<NewFlavorQuery>,
) -> impl IntoResponse {
    let selected_brand = load_selected_brand(&state, current_user.id, query.brand_id).await;
    let category_ledger_id = match &selected_brand {
        Some(b) => b.ledger_id,
        None => ledger::active_ledger_id(&session, &state, current_user.id).await,
    };
    FlavorNewTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        current_user_is_admin: current_user.is_admin,
        error: None,
        name: String::new(),
        reading: String::new(),
        new_brand_name: String::new(),
        capacity_grams: String::new(),
        selected_brand,
        kind_options: kind_form_options(""),
        taste_tag_options: taste_tag_form_options(&state, category_ledger_id, &[]).await,
    }
}

async fn flavor_new_error(
    state: &AppState,
    current_user: &CurrentUser,
    session: &Session,
    input: &FlavorFormInput,
    message: String,
) -> axum::response::Response {
    let selected_brand = load_selected_brand(state, current_user.id, input.brand_id).await;
    let category_ledger_id = match &selected_brand {
        Some(b) => b.ledger_id,
        None => ledger::active_ledger_id(session, state, current_user.id).await,
    };
    FlavorNewTemplate {
        display_name: current_user.display_name.clone(),
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        current_user_is_admin: current_user.is_admin,
        error: Some(message),
        name: input.name.clone(),
        reading: input.reading.clone(),
        new_brand_name: input.new_brand_name.clone(),
        capacity_grams: input.capacity_grams.clone(),
        selected_brand,
        kind_options: kind_form_options(&input.flavor_kind),
        taste_tag_options: taste_tag_form_options(state, category_ledger_id, &input.taste_tags)
            .await,
    }
    .into_response()
}

/// ブランドIDを解決し、そのブランドが属する台帳IDも合わせて返す
/// （新規フレーバーは選択/新規作成したブランドと同じ台帳に属する）。
async fn resolve_brand_id(
    state: &AppState,
    owner_user_id: i64,
    active_ledger_id: i64,
    selected_brand_id: Option<i64>,
    new_brand_name: &str,
) -> Result<(i64, i64), String> {
    let new_brand_name = new_brand_name.trim();
    if !new_brand_name.is_empty() {
        let result =
            sqlx::query("INSERT INTO brands (owner_user_id, ledger_id, name) VALUES (?, ?, ?)")
                .bind(owner_user_id)
                .bind(active_ledger_id)
                .bind(new_brand_name)
                .execute(&state.db)
                .await;
        return match result {
            Ok(res) => {
                crate::brand_templates::fill_missing_logos(&state.db, &state.upload_dir).await;
                Ok((res.last_insert_rowid(), active_ledger_id))
            }
            Err(_) => {
                let existing = sqlx::query_as::<_, (i64,)>(
                    "SELECT id FROM brands WHERE ledger_id = ? AND name = ?",
                )
                .bind(active_ledger_id)
                .bind(new_brand_name)
                .fetch_optional(&state.db)
                .await
                .ok()
                .flatten();
                existing
                    .map(|(id,)| (id, active_ledger_id))
                    .ok_or_else(|| "ブランドの登録に失敗しました。".to_string())
            }
        };
    }

    let Some(brand_id) = selected_brand_id else {
        return Err("ブランドを選択するか、新しいブランド名を入力してください。".to_string());
    };
    sqlx::query_as::<_, (i64,)>("SELECT ledger_id FROM brands WHERE id = ? AND owner_user_id = ?")
        .bind(brand_id)
        .bind(owner_user_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .map(|(ledger_id,)| (brand_id, ledger_id))
        .ok_or_else(|| "選択したブランドが見つかりません。".to_string())
}

async fn create(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    mut multipart: axum::extract::Multipart,
) -> axum::response::Response {
    let ledger_id = ledger::active_ledger_id(&session, &state, current_user.id).await;
    let mut input = FlavorFormInput::default();
    let mut box_image_path: Option<String> = None;
    let mut upload_error: Option<String> = None;

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(_) => break,
        };
        match field.name().map(|s| s.to_string()).as_deref() {
            Some("name") => input.name = field.text().await.unwrap_or_default(),
            Some("brand_id") => {
                input.brand_id = field.text().await.unwrap_or_default().parse().ok();
            }
            Some("reading") => input.reading = field.text().await.unwrap_or_default(),
            Some("capacity_grams") => input.capacity_grams = field.text().await.unwrap_or_default(),
            Some("new_brand_name") => input.new_brand_name = field.text().await.unwrap_or_default(),
            Some("flavor_kind") => input.flavor_kind = field.text().await.unwrap_or_default(),
            Some("taste_tags") => {
                if let Ok(text) = field.text().await {
                    if let Ok(id) = text.parse() {
                        input.taste_tags.push(id);
                    }
                }
            }
            Some("box_image") => {
                match save_uploaded_image(field, &state.upload_dir, "flavors").await {
                    Ok(Some(uploaded)) => box_image_path = Some(uploaded.relative_path),
                    Ok(None) => {}
                    Err(e) => upload_error = Some(e),
                }
            }
            _ => {}
        }
    }

    input.name = input.name.trim().to_string();
    if input.name.is_empty() {
        return flavor_new_error(
            &state,
            &current_user,
            &session,
            &input,
            "フレーバー名を入力してください。".to_string(),
        )
        .await;
    }
    let Some(kind) = FlavorKind::from_str_opt(&input.flavor_kind) else {
        return flavor_new_error(
            &state,
            &current_user,
            &session,
            &input,
            "種類を選択してください。".to_string(),
        )
        .await;
    };
    let capacity_grams = parse_capacity(&input.capacity_grams);
    if capacity_grams.is_none() && !input.capacity_grams.trim().is_empty() {
        return flavor_new_error(
            &state,
            &current_user,
            &session,
            &input,
            "内容量は0より大きい数字で入力してください。".to_string(),
        )
        .await;
    }
    if let Some(e) = upload_error {
        return flavor_new_error(&state, &current_user, &session, &input, e).await;
    }

    let (resolved_brand_id, resolved_ledger_id) = match resolve_brand_id(
        &state,
        current_user.id,
        ledger_id,
        input.brand_id,
        &input.new_brand_name,
    )
    .await
    {
        Ok(ids) => ids,
        Err(e) => return flavor_new_error(&state, &current_user, &session, &input, e).await,
    };

    let reading_opt = none_if_empty(&input.reading);

    let result = sqlx::query(
        "INSERT INTO flavors (owner_user_id, ledger_id, brand_id, name, box_image_path, flavor_kind, reading, capacity_grams) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(current_user.id)
    .bind(resolved_ledger_id)
    .bind(resolved_brand_id)
    .bind(&input.name)
    .bind(&box_image_path)
    .bind(kind.as_str())
    .bind(&reading_opt)
    .bind(capacity_grams)
    .execute(&state.db)
    .await;

    let flavor_id = match result {
        Ok(res) => res.last_insert_rowid(),
        Err(_) => {
            return flavor_new_error(
                &state,
                &current_user,
                &session,
                &input,
                "そのブランドに同名のフレーバーが既に登録されています。".to_string(),
            )
            .await
        }
    };

    for tag_id in input.taste_tags {
        let _ = sqlx::query(
            "INSERT INTO flavor_taste_categories (flavor_id, taste_category_id)
             SELECT ?, id FROM taste_categories WHERE id = ? AND ledger_id = ?",
        )
        .bind(flavor_id)
        .bind(tag_id)
        .bind(resolved_ledger_id)
        .execute(&state.db)
        .await;
    }

    Redirect::to(&format!("/flavors/{flavor_id}")).into_response()
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct FlavorDetailRow {
    id: i64,
    owner_user_id: i64,
    brand_id: i64,
    name: String,
    box_image_path: Option<String>,
    flavor_kind: String,
    remaining_percent: f64,
    notes: Option<String>,
    reading: Option<String>,
    capacity_grams: Option<f64>,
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
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    id: i64,
    name: String,
    owner_user_id: i64,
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
    is_owner: bool,
    capacity_grams_rounded: Option<i64>,
    remaining_grams_rounded: i64,
    tab_info: bool,
    tab_rating: bool,
    tab_mix: bool,
    active_tab_index: i32,
}

async fn show(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    Query(query): Query<ShowQuery>,
) -> impl IntoResponse {
    let flavor = sqlx::query_as::<_, FlavorDetailRow>(
        "SELECT id, owner_user_id, brand_id, name, box_image_path, flavor_kind, remaining_percent, notes, reading, capacity_grams
         FROM flavors WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some(flavor) = flavor else {
        return Redirect::to("/flavors").into_response();
    };

    let is_owner = flavor.owner_user_id == current_user.id;
    if !access::can_view(&session, &state, current_user.id, flavor.owner_user_id).await {
        return Redirect::to("/flavors").into_response();
    }

    let brand_name = sqlx::query_as::<_, (String,)>("SELECT name FROM brands WHERE id = ?")
        .bind(flavor.brand_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .map(|(n,)| n)
        .unwrap_or_default();

    let taste_tag_labels: Vec<String> = sqlx::query_as::<_, (String,)>(
        "SELECT tc.name FROM flavor_taste_categories ftc
         JOIN taste_categories tc ON tc.id = ftc.taste_category_id
         WHERE ftc.flavor_id = ? ORDER BY tc.sort_order, tc.id",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|(n,)| n)
    .collect();

    let (avg_rating, rating_count): (Option<f64>, i64) =
        sqlx::query_as("SELECT AVG(rating), COUNT(*) FROM flavor_ratings WHERE flavor_id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await
            .unwrap_or((None, 0));

    let your_rating: Option<i64> = sqlx::query_as::<_, (i64,)>(
        "SELECT rating FROM flavor_ratings WHERE flavor_id = ? AND user_id = ?",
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

    let mixes = sqlx::query_as::<_, MixUsage>(
        "SELECT m.id, m.name, mf.ratio_percent
         FROM mix_flavors mf JOIN mixes m ON m.id = mf.mix_id
         WHERE mf.flavor_id = ? AND (m.is_public = 1 OR m.owner_user_id = ?) ORDER BY m.name",
    )
    .bind(id)
    .bind(current_user.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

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

    FlavorShowTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        current_user_is_admin: current_user.is_admin,
        id: flavor.id,
        name: flavor.name,
        owner_user_id: flavor.owner_user_id,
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
        is_owner,
        capacity_grams_rounded,
        remaining_grams_rounded,
        tab_info: tab == "info",
        tab_rating: tab == "rating",
        tab_mix: tab == "mix",
        active_tab_index,
    }
    .into_response()
}

async fn ensure_owner(state: &AppState, id: i64, owner_user_id: i64) -> bool {
    sqlx::query_as::<_, (i64,)>("SELECT owner_user_id FROM flavors WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .map(|(o,)| o == owner_user_id)
        .unwrap_or(false)
}

#[derive(Deserialize)]
pub struct RemainingForm {
    percent: f64,
}

async fn update_remaining(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<RemainingForm>,
) -> impl IntoResponse {
    if !ensure_owner(&state, id, current_user.id).await || !(0.0..=100.0).contains(&form.percent) {
        return Redirect::to("/flavors");
    }
    let _ = sqlx::query(
        "UPDATE flavors SET remaining_percent = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(form.percent)
    .bind(id)
    .execute(&state.db)
    .await;
    Redirect::to(&format!("/flavors/{id}?tab=info"))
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
        return Redirect::to(&format!("/flavors/{id}?tab=rating"));
    }
    let owner = sqlx::query_as::<_, (i64,)>("SELECT owner_user_id FROM flavors WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
    let Some((owner_id,)) = owner else {
        return Redirect::to("/flavors");
    };
    if !access::can_view(&session, &state, current_user.id, owner_id).await {
        return Redirect::to("/flavors");
    }
    let _ = sqlx::query(
        "INSERT INTO flavor_ratings (flavor_id, user_id, rating) VALUES (?, ?, ?)
         ON CONFLICT(flavor_id, user_id) DO UPDATE SET rating = excluded.rating, updated_at = datetime('now')",
    )
    .bind(id)
    .bind(current_user.id)
    .bind(form.rating)
    .execute(&state.db)
    .await;
    Redirect::to(&format!("/flavors/{id}?tab=rating"))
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
        return Redirect::to("/flavors");
    }
    let _ = sqlx::query("UPDATE flavors SET notes = ?, updated_at = datetime('now') WHERE id = ?")
        .bind(form.notes)
        .bind(id)
        .execute(&state.db)
        .await;
    Redirect::to(&format!("/flavors/{id}?tab=rating"))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct FlavorEditRow {
    id: i64,
    owner_user_id: i64,
    name: String,
    box_image_path: Option<String>,
    reading: Option<String>,
    flavor_kind: String,
    ledger_id: i64,
    capacity_grams: Option<f64>,
}

#[derive(Template, WebTemplate)]
#[template(path = "flavor_edit.html")]
struct FlavorEditTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    id: i64,
    name: String,
    box_image_path: Option<String>,
    reading: Option<String>,
    capacity_grams: Option<f64>,
    kind_options: Vec<KindFormOption>,
    taste_tag_options: Vec<TasteTagOption>,
}

async fn edit_form(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let flavor = sqlx::query_as::<_, FlavorEditRow>(
        "SELECT id, owner_user_id, name, box_image_path, reading, flavor_kind, ledger_id, capacity_grams FROM flavors WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some(flavor) = flavor else {
        return Redirect::to("/flavors").into_response();
    };
    if flavor.owner_user_id != current_user.id {
        return Redirect::to(&format!("/flavors/{id}")).into_response();
    }

    let selected_tags: Vec<i64> = sqlx::query_as::<_, (i64,)>(
        "SELECT taste_category_id FROM flavor_taste_categories WHERE flavor_id = ?",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|(t,)| t)
    .collect();

    FlavorEditTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        current_user_is_admin: current_user.is_admin,
        id: flavor.id,
        name: flavor.name,
        box_image_path: flavor.box_image_path,
        reading: flavor.reading,
        capacity_grams: flavor.capacity_grams,
        kind_options: kind_form_options(&flavor.flavor_kind),
        taste_tag_options: taste_tag_form_options(&state, flavor.ledger_id, &selected_tags).await,
    }
    .into_response()
}

async fn update_details(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    mut multipart: axum::extract::Multipart,
) -> impl IntoResponse {
    if !ensure_owner(&state, id, current_user.id).await {
        return Redirect::to("/flavors");
    }

    let mut name = String::new();
    let mut reading = String::new();
    let mut flavor_kind = String::new();
    let mut capacity_grams = String::new();
    let mut taste_tags: Vec<i64> = Vec::new();
    let mut remove_image = false;
    let mut new_image_path: Option<String> = None;

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(_) => break,
        };
        match field.name() {
            Some("name") => name = field.text().await.unwrap_or_default(),
            Some("reading") => reading = field.text().await.unwrap_or_default(),
            Some("flavor_kind") => flavor_kind = field.text().await.unwrap_or_default(),
            Some("capacity_grams") => capacity_grams = field.text().await.unwrap_or_default(),
            Some("taste_tags") => {
                if let Ok(text) = field.text().await {
                    if let Ok(tag_id) = text.parse() {
                        taste_tags.push(tag_id);
                    }
                }
            }
            Some("remove_image") => remove_image = true,
            Some("box_image") => {
                match save_uploaded_image(field, &state.upload_dir, "flavors").await {
                    Ok(Some(uploaded)) => new_image_path = Some(uploaded.relative_path),
                    Ok(None) => {}
                    Err(e) => tracing::warn!("flavor image update failed: {e}"),
                }
            }
            _ => {}
        }
    }

    if new_image_path.is_some() || remove_image {
        let _ = sqlx::query(
            "UPDATE flavors SET box_image_path = ?, updated_at = datetime('now') WHERE id = ?",
        )
        .bind(&new_image_path)
        .bind(id)
        .execute(&state.db)
        .await;
    }

    let name_trimmed = name.trim();
    if !name_trimmed.is_empty() {
        if let Some(kind) = FlavorKind::from_str_opt(flavor_kind.trim()) {
            let capacity_grams_opt = parse_capacity(&capacity_grams);
            let _ = sqlx::query(
                "UPDATE flavors SET name = ?, reading = ?, flavor_kind = ?, capacity_grams = ?, updated_at = datetime('now') WHERE id = ?",
            )
            .bind(name_trimmed)
            .bind(none_if_empty(&reading))
            .bind(kind.as_str())
            .bind(capacity_grams_opt)
            .bind(id)
            .execute(&state.db)
            .await;

            let flavor_ledger_id: i64 =
                sqlx::query_as::<_, (i64,)>("SELECT ledger_id FROM flavors WHERE id = ?")
                    .bind(id)
                    .fetch_one(&state.db)
                    .await
                    .map(|(l,)| l)
                    .unwrap_or(0);

            let _ = sqlx::query("DELETE FROM flavor_taste_categories WHERE flavor_id = ?")
                .bind(id)
                .execute(&state.db)
                .await;
            for tag_id in &taste_tags {
                let _ = sqlx::query(
                    "INSERT INTO flavor_taste_categories (flavor_id, taste_category_id)
                     SELECT ?, id FROM taste_categories WHERE id = ? AND ledger_id = ?",
                )
                .bind(id)
                .bind(tag_id)
                .bind(flavor_ledger_id)
                .execute(&state.db)
                .await;
            }
        }
    }

    Redirect::to(&format!("/flavors/{id}?tab=info"))
}
