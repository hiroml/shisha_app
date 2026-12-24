use crate::access;
use crate::auth::CurrentUser;
use crate::brand_templates::{self, BrandTemplate, BRAND_TEMPLATES};
use crate::image_upload::save_uploaded_image;
use crate::ledger::{self, LedgerOption};
use crate::models::{empty_string_as_none, none_if_empty, Brand, FlavorKind};
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Multipart, Path, Query, State};
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use tower_sessions::Session;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/brands", get(list).post(create))
        .route("/brands/new", get(new_form))
        .route("/brands/from-template", post(create_from_template))
        .route("/brands/{id}", get(show))
        .route("/brands/{id}/edit", get(edit_form).post(update))
        .route("/brands/{id}/delete", post(delete))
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

#[derive(Template, WebTemplate)]
#[template(path = "brands_list.html")]
struct BrandsListTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    brand_groups: Vec<BrandGroup>,
    brand_count: usize,
    owner_display_name: Option<String>,
    q: String,
    region: String,
    pick_for: String,
    ledgers: Vec<LedgerOption>,
    is_own: bool,
    target_user_id: i64,
    target_ledger_id: i64,
    ledger_switch_redirect: &'static str,
    template_groups: Vec<TemplateGroup>,
    template_count: usize,
}

struct BrandGroup {
    label: &'static str,
    brands: Vec<Brand>,
}

struct TemplateGroup {
    label: &'static str,
    templates: Vec<TemplateCard>,
}

struct TemplateCard {
    template: &'static BrandTemplate,
    logo_file_name: Option<String>,
}

/// まだ登録していない有名ブランドを種別ごとに返す。検索条件にも従う。
async fn unregistered_templates(
    state: &AppState,
    user_id: i64,
    q: &str,
    region: &str,
) -> Vec<TemplateGroup> {
    let registered: Vec<String> =
        sqlx::query_as::<_, (String,)>("SELECT name FROM brands WHERE owner_user_id = ?")
            .bind(user_id)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|(n,)| n.to_lowercase())
            .collect();
    let q = q.to_lowercase();

    FlavorKind::all()
        .into_iter()
        .map(|kind| TemplateGroup {
            label: kind.label_ja(),
            templates: BRAND_TEMPLATES
                .iter()
                .filter(|t| t.kind == kind)
                .filter(|t| !registered.contains(&t.name.to_lowercase()))
                .filter(|t| t.name.to_lowercase().contains(&q) || t.reading.contains(&q))
                .filter(|t| t.region.contains(region))
                .map(|template| TemplateCard {
                    template,
                    logo_file_name: template.logo_file_name(),
                })
                .collect(),
        })
        .filter(|g| !g.templates.is_empty())
        .collect()
}

async fn list(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<ListQuery>,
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

    let brand_count = brands.len();
    let mut brand_groups: Vec<BrandGroup> = FlavorKind::all()
        .into_iter()
        .map(|k| k.label_ja())
        .chain(["種類が未設定"])
        .map(|label| BrandGroup {
            label,
            brands: Vec::new(),
        })
        .collect();
    for brand in brands {
        brand_groups[brand.kind_rank()].brands.push(brand);
    }
    brand_groups.retain(|g| !g.brands.is_empty());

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

    let template_groups = if is_own {
        unregistered_templates(&state, current_user.id, &q_trim, &region_trim).await
    } else {
        Vec::new()
    };

    let template_count = template_groups.iter().map(|g| g.templates.len()).sum();

    BrandsListTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        brand_groups,
        brand_count,
        owner_display_name,
        q: query.q,
        region: query.region,
        pick_for: query.pick_for,
        ledgers,
        is_own,
        target_user_id,
        target_ledger_id,
        ledger_switch_redirect: "/brands",
        template_groups,
        template_count,
    }
    .into_response()
}

#[derive(Deserialize)]
pub struct FromTemplateForm {
    slug: String,
    #[serde(default)]
    pick_for: String,
}

async fn create_from_template(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Form(form): Form<FromTemplateForm>,
) -> impl IntoResponse {
    let Some(template) = brand_templates::find(&form.slug) else {
        return Redirect::to("/brands");
    };
    let existing = sqlx::query_as::<_, (i64,)>(
        "SELECT id FROM brands WHERE owner_user_id = ? AND name = ? COLLATE NOCASE",
    )
    .bind(current_user.id)
    .bind(template.name)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let brand_id = match existing {
        Some((id,)) => id,
        None => {
            let ledger_id = ledger::active_ledger_id(&session, &state, current_user.id).await;
            let result = sqlx::query(
                "INSERT INTO brands (owner_user_id, ledger_id, name, logo_image_path, region, reading, primary_kind, description) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(current_user.id)
            .bind(ledger_id)
            .bind(template.name)
            .bind(template.copy_logo(&state.upload_dir))
            .bind(none_if_empty(template.region))
            .bind(none_if_empty(template.reading))
            .bind(template.kind.as_str())
            .bind(none_if_empty(template.description))
            .execute(&state.db)
            .await;
            match result {
                Ok(res) => res.last_insert_rowid(),
                Err(e) => {
                    tracing::warn!("brand template creation failed: {e}");
                    return Redirect::to("/brands");
                }
            }
        }
    };

    if form.pick_for == "flavor" {
        Redirect::to(&format!("/flavors/new?brand_id={brand_id}"))
    } else {
        Redirect::to(&format!("/brands/{brand_id}"))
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

#[derive(Template, WebTemplate)]
#[template(path = "brand_new.html")]
struct BrandNewTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    error: Option<String>,
    name: String,
    region: String,
    reading: String,
    description: String,
    kind_options: Vec<BrandKindOption>,
}

async fn new_form(current_user: CurrentUser) -> impl IntoResponse {
    BrandNewTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        error: None,
        name: String::new(),
        region: String::new(),
        reading: String::new(),
        description: String::new(),
        kind_options: brand_kind_options(""),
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
                current_user_is_admin: current_user.is_admin,
                error: Some(error),
                kind_options: brand_kind_options(&primary_kind),
                name,
                region,
                reading,
                description,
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
        Ok(res) => {
            brand_templates::fill_missing_logos(&state.db, &state.upload_dir).await;
            Redirect::to(&format!("/brands/{}", res.last_insert_rowid())).into_response()
        }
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

#[derive(Template, WebTemplate)]
#[template(path = "brand_show.html")]
struct BrandShowTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    brand: Brand,
    flavors: Vec<FlavorSummary>,
    is_owner: bool,
}

async fn show(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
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
    if !access::can_view(&session, &state, current_user.id, brand.owner_user_id).await {
        return Redirect::to("/brands").into_response();
    }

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
        current_user_is_admin: current_user.is_admin,
        brand,
        flavors,
        is_owner,
    }
    .into_response()
}

#[derive(Template, WebTemplate)]
#[template(path = "brand_edit.html")]
struct BrandEditTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    brand: Brand,
    kind_options: Vec<BrandKindOption>,
    flavor_count: i64,
    move_targets: Vec<MoveTarget>,
    delete_error: Option<&'static str>,
}

#[derive(sqlx::FromRow)]
struct MoveTarget {
    id: i64,
    name: String,
}

#[derive(Deserialize)]
struct EditQuery {
    #[serde(default)]
    delete_error: String,
}

async fn edit_form(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<EditQuery>,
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
    let flavor_count =
        sqlx::query_as::<_, (i64,)>("SELECT COUNT(*) FROM flavors WHERE brand_id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await
            .map_or(0, |(n,)| n);
    let move_targets = sqlx::query_as::<_, MoveTarget>(
        "SELECT id, name FROM brands
         WHERE id <> ?1 AND ledger_id = (SELECT ledger_id FROM brands WHERE id = ?1) ORDER BY name",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    BrandEditTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        brand,
        kind_options,
        flavor_count,
        move_targets,
        delete_error: match query.delete_error.as_str() {
            "" => None,
            "same_name" => Some("移動先に同じ名前のフレーバーがあるため、削除を中止しました。どちらかの名前を変えてからお試しください。"),
            _ => Some("削除できませんでした。フレーバーの移動先を選んでください。"),
        },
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
            "UPDATE brands SET logo_image_path = ?, logo_removed = ?, updated_at = datetime('now') WHERE id = ?",
        )
        .bind(&new_logo_path)
        .bind(new_logo_path.is_none())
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

#[derive(Deserialize)]
struct DeleteForm {
    #[serde(default, deserialize_with = "empty_string_as_none")]
    move_to: Option<i64>,
}

/// ブランドを削除する。フレーバーがあれば、同じ台帳の別ブランドへ移してから削除する。
/// フレーバーごと消すと、それを使うミックスの記録まで壊れるため。
async fn delete(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<DeleteForm>,
) -> Redirect {
    match delete_brand(&state.db, current_user.id, id, form.move_to).await {
        Ok(()) => match form.move_to {
            Some(target) => Redirect::to(&format!("/brands/{target}")),
            None => Redirect::to("/brands"),
        },
        Err(e) => {
            let same_name = e
                .as_database_error()
                .is_some_and(|e| e.is_unique_violation());
            let reason = if same_name { "same_name" } else { "failed" };
            Redirect::to(&format!("/brands/{id}/edit?delete_error={reason}"))
        }
    }
}

async fn delete_brand(
    db: &sqlx::SqlitePool,
    user_id: i64,
    id: i64,
    move_to: Option<i64>,
) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    if let Some(target) = move_to {
        sqlx::query(
            "UPDATE flavors SET brand_id = ?1
             WHERE brand_id = ?2 AND EXISTS (
               SELECT 1 FROM brands a JOIN brands b ON a.ledger_id = b.ledger_id
               WHERE a.id = ?1 AND b.id = ?2 AND a.id <> b.id
                 AND a.owner_user_id = ?3 AND b.owner_user_id = ?3)",
        )
        .bind(target)
        .bind(id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    }
    let deleted = sqlx::query(
        "DELETE FROM brands WHERE id = ?1 AND owner_user_id = ?2
           AND NOT EXISTS (SELECT 1 FROM flavors WHERE brand_id = ?1)",
    )
    .bind(id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    if deleted.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }
    tx.commit().await
}
