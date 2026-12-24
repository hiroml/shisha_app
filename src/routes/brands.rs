use crate::auth::CurrentUser;
use crate::image_upload::save_uploaded_image;
use crate::ledger::{self, LedgerOption};
use crate::models::{empty_string_as_none, none_if_empty, Brand, FlavorKind};
use crate::state::AppState;
use askama::Template;
use askama_axum::IntoResponse;
use axum::extract::{Multipart, Path, Query, State};
use axum::response::Redirect;
use axum::routing::get;
use axum::Router;
use serde::Deserialize;
use tower_sessions::Session;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/brands", get(list).post(create))
        .route("/brands/new", get(new_form))
        .route("/brands/:id", get(show))
        .route("/brands/:id/edit", get(edit_form).post(update))
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    region: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    user_id: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    ledger_id: Option<i64>,
    #[serde(default)]
    pick_for: String,
}

#[derive(Template)]
#[template(path = "brands_list.html")]
struct BrandsListTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    brands: Vec<Brand>,
    owner_display_name: Option<String>,
    q: String,
    region: String,
    pick_for: String,
    ledgers: Vec<LedgerOption>,
    is_own: bool,
    target_user_id: i64,
    target_ledger_id: i64,
    ledger_switch_redirect: &'static str,
}

async fn list(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<ListQuery>,
) -> impl IntoResponse {
    let target_user_id = query.user_id.unwrap_or(current_user.id);
    let is_own = target_user_id == current_user.id;
    let target_ledger_id =
        ledger::resolve_target_ledger_id(&session, &state, target_user_id, is_own, query.ledger_id)
            .await;
    let ledgers = ledger::ledger_options(&state, target_user_id, target_ledger_id).await;

    let q_trim = query.q.trim().to_string();
    let like = format!("%{q_trim}%");
    let region_trim = query.region.trim().to_string();
    let region_like = format!("%{region_trim}%");

    let brands = sqlx::query_as::<_, Brand>(
        "SELECT id, owner_user_id, name, logo_image_path, region, reading, primary_kind, description FROM brands
         WHERE ledger_id = ?
           AND (? = '' OR name LIKE ? OR reading LIKE ?)
           AND (? = '' OR region LIKE ?)
         ORDER BY name",
    )
    .bind(target_ledger_id)
    .bind(&q_trim)
    .bind(&like)
    .bind(&like)
    .bind(&region_trim)
    .bind(&region_like)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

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

    BrandsListTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        brands,
        owner_display_name,
        q: query.q,
        region: query.region,
        pick_for: query.pick_for,
        ledgers,
        is_own,
        target_user_id,
        target_ledger_id,
        ledger_switch_redirect: "/brands",
    }
}

struct BrandKindOption {
    value: &'static str,
    label: &'static str,
    selected: bool,
}

fn brand_kind_options(selected_kind: &str) -> Vec<BrandKindOption> {
    FlavorKind::all()
        .into_iter()
        .map(|k| BrandKindOption {
            value: k.as_str(),
            label: k.label_ja(),
            selected: selected_kind == k.as_str(),
        })
        .collect()
}

const BRAND_TEMPLATES_NON_NICOTINE: [&str; 4] = ["korodo", "Chabacco", "starline", "tombacco"];
const BRAND_TEMPLATES_BLONDE: [&str; 16] = [
    "Al Fakher",
    "Mazaya",
    "Al Waha",
    "Afzal",
    "Starbuzz",
    "Fumari",
    "Social Smoke",
    "dozaj",
    "debaj",
    "oduman",
    "Golden Layalina",
    "khaleej",
    "royal smokin",
    "alfakhama",
    "LIRRA",
    "MARAKI",
];
const BRAND_TEMPLATES_DARK: [&str; 5] = ["DARKSIDE", "DOZAJ BLACK", "KISMET", "MEZZA", "DEUS"];
const BRAND_TEMPLATES_CIGAR: [&str; 2] = ["KRAKEN", "Bonche"];

#[derive(Template)]
#[template(path = "brand_new.html")]
struct BrandNewTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    error: Option<String>,
    name: String,
    region: String,
    reading: String,
    description: String,
    kind_options: Vec<BrandKindOption>,
    brand_templates_non_nicotine: &'static [&'static str],
    brand_templates_blonde: &'static [&'static str],
    brand_templates_dark: &'static [&'static str],
    brand_templates_cigar: &'static [&'static str],
}

async fn new_form(current_user: CurrentUser) -> impl IntoResponse {
    BrandNewTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        error: None,
        name: String::new(),
        region: String::new(),
        reading: String::new(),
        description: String::new(),
        kind_options: brand_kind_options(""),
        brand_templates_non_nicotine: &BRAND_TEMPLATES_NON_NICOTINE,
        brand_templates_blonde: &BRAND_TEMPLATES_BLONDE,
        brand_templates_dark: &BRAND_TEMPLATES_DARK,
        brand_templates_cigar: &BRAND_TEMPLATES_CIGAR,
    }
}

async fn create(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    mut multipart: Multipart,
) -> impl IntoResponse {
    let mut name = String::new();
    let mut region = String::new();
    let mut reading = String::new();
    let mut description = String::new();
    let mut primary_kind = String::new();
    let mut logo_path: Option<String> = None;
    let mut upload_error: Option<String> = None;

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(_) => break,
        };
        match field.name() {
            Some("name") => {
                name = field.text().await.unwrap_or_default();
            }
            Some("region") => {
                region = field.text().await.unwrap_or_default();
            }
            Some("reading") => {
                reading = field.text().await.unwrap_or_default();
            }
            Some("description") => {
                description = field.text().await.unwrap_or_default();
            }
            Some("primary_kind") => {
                primary_kind = field.text().await.unwrap_or_default();
            }
            Some("logo") => match save_uploaded_image(field, &state.upload_dir, "brands").await {
                Ok(Some(uploaded)) => logo_path = Some(uploaded.relative_path),
                Ok(None) => {}
                Err(e) => upload_error = Some(e),
            },
            _ => {}
        }
    }

    let name = name.trim().to_string();
    let region_opt = none_if_empty(&region);
    let reading_opt = none_if_empty(&reading);
    let description_opt = none_if_empty(&description);
    let primary_kind_opt = FlavorKind::from_str_opt(primary_kind.trim()).map(|k| k.as_str());

    let make_error_template =
        |error: String, name: String, region: String, reading: String, description: String| {
            BrandNewTemplate {
                display_name: current_user.display_name.clone(),
                current_user_id: current_user.id,
                current_user_avatar: current_user.avatar_image_path.clone(),
                error: Some(error),
                kind_options: brand_kind_options(&primary_kind),
                name,
                region,
                reading,
                description,
                brand_templates_non_nicotine: &BRAND_TEMPLATES_NON_NICOTINE,
                brand_templates_blonde: &BRAND_TEMPLATES_BLONDE,
                brand_templates_dark: &BRAND_TEMPLATES_DARK,
                brand_templates_cigar: &BRAND_TEMPLATES_CIGAR,
            }
        };

    if name.is_empty() {
        return make_error_template(
            "ブランド名を入力してください。".to_string(),
            name,
            region,
            reading,
            description,
        )
        .into_response();
    }
    if let Some(e) = upload_error {
        return make_error_template(e, name, region, reading, description).into_response();
    }

    let active_ledger_id = ledger::active_ledger_id(&session, &state, current_user.id).await;

    let result = sqlx::query(
        "INSERT INTO brands (owner_user_id, ledger_id, name, logo_image_path, region, reading, primary_kind, description) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(current_user.id)
    .bind(active_ledger_id)
    .bind(&name)
    .bind(&logo_path)
    .bind(&region_opt)
    .bind(&reading_opt)
    .bind(primary_kind_opt)
    .bind(&description_opt)
    .execute(&state.db)
    .await;

    match result {
        Ok(res) => Redirect::to(&format!("/brands/{}", res.last_insert_rowid())).into_response(),
        Err(_) => make_error_template(
            "そのブランド名は既に登録されています。".to_string(),
            name,
            region,
            reading,
            description,
        )
        .into_response(),
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct FlavorSummary {
    id: i64,
    name: String,
    box_image_path: Option<String>,
    flavor_kind: String,
    remaining_percent: f64,
}

impl FlavorSummary {
    fn kind_label(&self) -> &'static str {
        crate::models::FlavorKind::from_str_opt(&self.flavor_kind)
            .map(|k| k.label_ja())
            .unwrap_or("-")
    }

    fn remaining_percent_rounded(&self) -> i64 {
        self.remaining_percent.round() as i64
    }

    fn remaining_band(&self) -> &'static str {
        crate::models::remaining_band(self.remaining_percent)
    }
}

#[derive(Template)]
#[template(path = "brand_show.html")]
struct BrandShowTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    brand: Brand,
    flavors: Vec<FlavorSummary>,
    is_owner: bool,
}

async fn show(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let brand = sqlx::query_as::<_, Brand>(
        "SELECT id, owner_user_id, name, logo_image_path, region, reading, primary_kind, description FROM brands WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some(brand) = brand else {
        return Redirect::to("/brands").into_response();
    };

    let is_owner = brand.owner_user_id == current_user.id;

    let flavors = sqlx::query_as::<_, FlavorSummary>(
        "SELECT id, name, box_image_path, flavor_kind, remaining_percent FROM flavors WHERE brand_id = ? ORDER BY name",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    BrandShowTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        brand,
        flavors,
        is_owner,
    }
    .into_response()
}

#[derive(Template)]
#[template(path = "brand_edit.html")]
struct BrandEditTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    brand: Brand,
    kind_options: Vec<BrandKindOption>,
}

async fn edit_form(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let brand = sqlx::query_as::<_, Brand>(
        "SELECT id, owner_user_id, name, logo_image_path, region, reading, primary_kind, description FROM brands WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some(brand) = brand else {
        return Redirect::to("/brands").into_response();
    };
    if brand.owner_user_id != current_user.id {
        return Redirect::to(&format!("/brands/{id}")).into_response();
    }

    let kind_options = brand_kind_options(brand.primary_kind.as_deref().unwrap_or(""));
    BrandEditTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        brand,
        kind_options,
    }
    .into_response()
}

async fn update(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    let owner = sqlx::query_as::<_, (i64,)>("SELECT owner_user_id FROM brands WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
    if owner.map(|(o,)| o) != Some(current_user.id) {
        return Redirect::to("/brands");
    }

    let mut name = String::new();
    let mut region = String::new();
    let mut reading = String::new();
    let mut description = String::new();
    let mut primary_kind = String::new();
    let mut remove_logo = false;
    let mut new_logo_path: Option<String> = None;

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(_) => break,
        };
        match field.name() {
            Some("name") => name = field.text().await.unwrap_or_default(),
            Some("region") => region = field.text().await.unwrap_or_default(),
            Some("reading") => reading = field.text().await.unwrap_or_default(),
            Some("description") => description = field.text().await.unwrap_or_default(),
            Some("primary_kind") => primary_kind = field.text().await.unwrap_or_default(),
            Some("remove_logo") => remove_logo = true,
            Some("logo") => match save_uploaded_image(field, &state.upload_dir, "brands").await {
                Ok(Some(uploaded)) => new_logo_path = Some(uploaded.relative_path),
                Ok(None) => {}
                Err(e) => tracing::warn!("brand logo update failed: {e}"),
            },
            _ => {}
        }
    }

    if new_logo_path.is_some() || remove_logo {
        let _ = sqlx::query(
            "UPDATE brands SET logo_image_path = ?, updated_at = datetime('now') WHERE id = ?",
        )
        .bind(&new_logo_path)
        .bind(id)
        .execute(&state.db)
        .await;
    }

    let name_trimmed = name.trim();
    let primary_kind_opt = FlavorKind::from_str_opt(primary_kind.trim()).map(|k| k.as_str());
    if !name_trimmed.is_empty() {
        let _ = sqlx::query(
            "UPDATE brands SET name = ?, region = ?, reading = ?, description = ?, primary_kind = ?, updated_at = datetime('now') WHERE id = ?",
        )
        .bind(name_trimmed)
        .bind(none_if_empty(&region))
        .bind(none_if_empty(&reading))
        .bind(none_if_empty(&description))
        .bind(primary_kind_opt)
        .bind(id)
        .execute(&state.db)
        .await;
    }

    Redirect::to(&format!("/brands/{id}"))
}
