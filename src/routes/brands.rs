use crate::access::{back_to, IdPath, Viewer};
use crate::auth::CurrentUser;
use crate::brand_templates::{self, BrandTemplate, BRAND_TEMPLATES};
use crate::error::{is_unique_violation, AppError};
use crate::image_upload::save_uploaded_image;
use crate::ledger::LedgerOption;
use crate::models::{empty_string_as_none, none_if_empty, Brand, FlavorKind};
use crate::pricing::{price_text, template_prices, Price, PriceBook};
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Multipart, Path, Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;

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
    #[serde(default)]
    pick_for: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "brands_list.html")]
struct BrandsListTemplate {
    viewer: Viewer,
    brand_groups: Vec<BrandGroup>,
    brand_count: usize,
    q: String,
    region: String,
    pick_for: String,
    ledgers: Vec<LedgerOption>,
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
) -> Result<Vec<TemplateGroup>, sqlx::Error> {
    let registered: Vec<String> =
        sqlx::query_as::<_, (String,)>("SELECT name FROM brands WHERE owner_user_id = ?")
            .bind(user_id)
            .fetch_all(&state.db)
            .await?
            .into_iter()
            .map(|(n,)| n.to_lowercase())
            .collect();
    let q = q.to_lowercase();

    Ok(FlavorKind::all()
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
        .collect())
}

pub(super) async fn list(
    viewer: Viewer,
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> Result<Response, AppError> {
    let q_trim = query.q.trim().to_string();
    let like = format!("%{q_trim}%");
    let region_trim = query.region.trim().to_string();
    let region_like = format!("%{region_trim}%");

    let brands = sqlx::query_as::<_, Brand>(
        "SELECT id, name, logo_image_path, region, reading, primary_kind, description FROM brands
         WHERE ledger_id = ?
           AND (? = '' OR name LIKE ? OR reading LIKE ?)
           AND (? = '' OR region LIKE ?)
         ORDER BY name",
    )
    .bind(viewer.ledger.id)
    .bind(&q_trim)
    .bind(&like)
    .bind(&like)
    .bind(&region_trim)
    .bind(&region_like)
    .fetch_all(&state.db)
    .await?;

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

    let template_groups = if viewer.can_edit() {
        unregistered_templates(&state, viewer.ledger.owner_user_id, &q_trim, &region_trim).await?
    } else {
        Vec::new()
    };

    let template_count = template_groups.iter().map(|g| g.templates.len()).sum();

    Ok(BrandsListTemplate {
        ledgers: viewer.ledgers(&state).await?,
        viewer,
        brand_groups,
        brand_count,
        q: query.q,
        region: query.region,
        pick_for: query.pick_for,
        ledger_switch_redirect: "/brands",
        template_groups,
        template_count,
    }
    .into_response())
}

#[derive(Deserialize)]
pub struct FromTemplateForm {
    slug: String,
    #[serde(default)]
    pick_for: String,
}

async fn create_from_template(
    viewer: Viewer,
    State(state): State<AppState>,
    Form(form): Form<FromTemplateForm>,
) -> Result<Redirect, AppError> {
    let Some(template) = brand_templates::find(&form.slug) else {
        return Ok(Redirect::to("/brands"));
    };
    let existing = sqlx::query_as::<_, (i64,)>(
        "SELECT id FROM brands WHERE owner_user_id = ? AND name = ? COLLATE NOCASE",
    )
    .bind(viewer.ledger.owner_user_id)
    .bind(template.name)
    .fetch_optional(&state.db)
    .await?;

    let brand_id = match existing {
        Some((id,)) => id,
        None => {
            sqlx::query(
                "INSERT INTO brands (owner_user_id, ledger_id, name, logo_image_path, region, reading, primary_kind, description) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(viewer.ledger.owner_user_id)
            .bind(viewer.ledger.id)
            .bind(template.name)
            .bind(template.copy_logo(&state.upload_dir))
            .bind(none_if_empty(template.region))
            .bind(none_if_empty(template.reading))
            .bind(template.kind.as_str())
            .bind(none_if_empty(template.description))
            .execute(&state.db)
            .await?
            .last_insert_rowid()
        }
    };

    Ok(if form.pick_for == "flavor" {
        Redirect::to(&format!("/flavors/new?brand_id={brand_id}"))
    } else {
        Redirect::to(&format!("/brands/{brand_id}"))
    })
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

const SAME_NAME: &str =
    "そのブランド名は既に登録されています（同じ持ち主の別の台帳にある場合も登録できません）。";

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
    viewer: Viewer,
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Response, AppError> {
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
        return Ok(make_error_template(
            "ブランド名を入力してください。".to_string(),
            name,
            region,
            reading,
            description,
        )
        .into_response());
    }
    if let Some(e) = upload_error {
        return Ok(make_error_template(e, name, region, reading, description).into_response());
    }

    let result = sqlx::query(
        "INSERT INTO brands (owner_user_id, ledger_id, name, logo_image_path, region, reading, primary_kind, description) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(viewer.ledger.owner_user_id)
    .bind(viewer.ledger.id)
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
            Ok(Redirect::to(&format!("/brands/{}", res.last_insert_rowid())).into_response())
        }
        Err(e) if is_unique_violation(&e) => {
            Ok(
                make_error_template(SAME_NAME.to_string(), name, region, reading, description)
                    .into_response(),
            )
        }
        Err(e) => Err(e.into()),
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
    viewer: Viewer,
    brand: Brand,
    flavors: Vec<FlavorSummary>,
    /// 標準価格。共有画面では空。
    prices: String,
}

pub(super) async fn show(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(IdPath { id }): Path<IdPath>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/brands"));
    }
    let brand = sqlx::query_as::<_, Brand>(
        "SELECT id, name, logo_image_path, region, reading, primary_kind, description FROM brands WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await?;

    let flavors = sqlx::query_as::<_, FlavorSummary>(
        "SELECT id, name, box_image_path, flavor_kind, remaining_percent FROM flavors WHERE brand_id = ? ORDER BY name",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;

    let prices = if viewer.can_edit() {
        let book = PriceBook::load(&state, viewer.ledger.id).await?;
        let texts: Vec<String> = book.prices(id).iter().map(price_text).collect();
        texts.join(" / ")
    } else {
        String::new()
    };

    Ok(BrandShowTemplate {
        viewer,
        prices,
        brand,
        flavors,
    }
    .into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "brand_edit.html")]
struct BrandEditTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    brand: Brand,
    prices: Vec<PriceInput>,
    has_template_prices: bool,
    error: Option<String>,
    kind_options: Vec<BrandKindOption>,
    flavor_count: i64,
    move_targets: Vec<MoveTarget>,
    /// このブランドのフレーバーを使うミックス。残っている間は、まとめて削除できない。
    used_in: Vec<MoveTarget>,
    delete_error: Option<&'static str>,
}

/// 標準価格の入力欄1行。誤りがあっても再表示できるよう文字列で持つ。
#[derive(Clone, Default, PartialEq)]
struct PriceInput {
    grams: String,
    yen: String,
}

const PRICE_ROWS: usize = 3;

fn price_inputs(prices: &[Price]) -> Vec<PriceInput> {
    prices
        .iter()
        .map(|p| PriceInput {
            grams: p.grams.to_string(),
            yen: p.yen.to_string(),
        })
        .collect()
}

/// 空の行は無視する。片方だけ、または不正な数字ならエラー。
fn parse_prices(inputs: &[PriceInput]) -> Result<Vec<Price>, String> {
    let positive = |text: &str| {
        text.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
    };
    let mut prices: Vec<Price> = Vec::new();
    for row in inputs {
        if row.grams.is_empty() && row.yen.is_empty() {
            continue;
        }
        let (Some(grams), Some(yen)) = (positive(&row.grams), positive(&row.yen)) else {
            return Err(
                "標準価格は、内容量と値段の両方を0より大きい数字で入力してください。".to_string(),
            );
        };
        if prices.iter().any(|p| p.grams == grams) {
            return Err("標準価格に同じ内容量が2つあります。".to_string());
        }
        prices.push(Price { grams, yen });
    }
    prices.sort_by(|a, b| a.grams.total_cmp(&b.grams));
    Ok(prices)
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

const FIND_LEDGER: &str = "SELECT ledger_id FROM brands WHERE id = ?";

async fn find_brand(state: &AppState, id: i64) -> Result<Brand, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, logo_image_path, region, reading, primary_kind, description
         FROM brands WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
}

async fn edit_form(
    current_user: CurrentUser,
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<EditQuery>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/brands"));
    }
    let brand = find_brand(&state, id).await?;
    let delete_error = match query.delete_error.as_str() {
        "" => None,
        "in_use" => Some("ミックスで使っているフレーバーがあるため、削除を中止しました。"),
        "same_name" => Some("移動先に同じ名前のフレーバーがあるため、削除を中止しました。どちらかの名前を変えてからお試しください。"),
        _ => Some("削除できませんでした。フレーバーの移動先を選んでください。"),
    };
    let book = PriceBook::load(&state, viewer.ledger.id).await?;
    let prices = price_inputs(book.prices(id));
    render_edit(current_user, &state, brand, prices, None, delete_error).await
}

async fn render_edit(
    current_user: CurrentUser,
    state: &AppState,
    brand: Brand,
    mut prices: Vec<PriceInput>,
    error: Option<String>,
    delete_error: Option<&'static str>,
) -> Result<Response, AppError> {
    let (flavor_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM flavors WHERE brand_id = ?")
        .bind(brand.id)
        .fetch_one(&state.db)
        .await?;
    let move_targets = sqlx::query_as::<_, MoveTarget>(
        "SELECT id, name FROM brands
         WHERE id <> ?1 AND ledger_id = (SELECT ledger_id FROM brands WHERE id = ?1) ORDER BY name",
    )
    .bind(brand.id)
    .fetch_all(&state.db)
    .await?;

    let used_in = sqlx::query_as::<_, MoveTarget>(
        "SELECT DISTINCT m.id, m.name FROM mixes m
         JOIN mix_flavors mf ON mf.mix_id = m.id JOIN flavors f ON f.id = mf.flavor_id
         WHERE f.brand_id = ? ORDER BY m.name",
    )
    .bind(brand.id)
    .fetch_all(&state.db)
    .await?;
    if prices.len() < PRICE_ROWS {
        prices.resize(PRICE_ROWS, PriceInput::default());
    }
    Ok(BrandEditTemplate {
        prices,
        has_template_prices: !template_prices(&brand.name).is_empty(),
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        kind_options: brand_kind_options(brand.primary_kind.as_deref().unwrap_or("")),
        brand,
        error,
        flavor_count,
        move_targets,
        used_in,
        delete_error,
    }
    .into_response())
}

async fn update(
    current_user: CurrentUser,
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    mut multipart: Multipart,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/brands"));
    }
    let mut brand = find_brand(&state, id).await?;
    let mut price_rows: Vec<PriceInput> = Vec::new();
    let mut remove_logo = false;
    let mut new_logo_path: Option<String> = None;
    let mut error: Option<String> = None;

    while let Ok(Some(field)) = multipart.next_field().await {
        match field.name() {
            Some("name") => brand.name = field.text().await.unwrap_or_default().trim().to_string(),
            Some("region") => {
                brand.region = none_if_empty(&field.text().await.unwrap_or_default());
            }
            Some("reading") => {
                brand.reading = none_if_empty(&field.text().await.unwrap_or_default());
            }
            Some("description") => {
                brand.description = none_if_empty(&field.text().await.unwrap_or_default());
            }
            Some("primary_kind") => {
                brand.primary_kind =
                    FlavorKind::from_str_opt(field.text().await.unwrap_or_default().trim())
                        .map(|k| k.as_str().to_string());
            }
            // 内容量・値段の順に、行ごとに並んで届く。
            Some("price_grams") => price_rows.push(PriceInput {
                grams: field.text().await.unwrap_or_default().trim().to_string(),
                yen: String::new(),
            }),
            Some("price_yen") => {
                let yen = field.text().await.unwrap_or_default().trim().to_string();
                if let Some(row) = price_rows.last_mut() {
                    row.yen = yen;
                }
            }
            Some("remove_logo") => remove_logo = true,
            Some("logo") => match save_uploaded_image(field, &state.upload_dir, "brands").await {
                Ok(Some(uploaded)) => new_logo_path = Some(uploaded.relative_path),
                Ok(None) => {}
                Err(e) => error = Some(e),
            },
            _ => {}
        }
    }
    if brand.name.is_empty() {
        error = Some("ブランド名を入力してください。".to_string());
    }
    let prices = match parse_prices(&price_rows) {
        Ok(prices) => prices,
        Err(e) => {
            error = error.or(Some(e));
            Vec::new()
        }
    };
    if error.is_some() {
        return render_edit(current_user, &state, brand, price_rows, error, None).await;
    }

    let mut tx = state.db.begin().await?;

    let result = sqlx::query(
        "UPDATE brands SET name = ?1, region = ?2, reading = ?3, description = ?4, primary_kind = ?5,
                logo_image_path = CASE WHEN ?6 THEN ?7 ELSE logo_image_path END,
                logo_removed = CASE WHEN ?6 THEN ?7 IS NULL ELSE logo_removed END,
                updated_at = datetime('now')
         WHERE id = ?8",
    )
    .bind(&brand.name)
    .bind(&brand.region)
    .bind(&brand.reading)
    .bind(&brand.description)
    .bind(&brand.primary_kind)
    .bind(new_logo_path.is_some() || remove_logo)
    .bind(&new_logo_path)
    .bind(id)
    .execute(&mut *tx)
    .await;
    match result {
        Err(e) if is_unique_violation(&e) => {
            drop(tx);
            render_edit(
                current_user,
                &state,
                brand,
                price_rows,
                Some(SAME_NAME.to_string()),
                None,
            )
            .await
        }
        result => {
            result?;
            save_prices(&mut tx, id, &brand.name, &prices).await?;
            tx.commit().await?;
            Ok(Redirect::to(&format!("/brands/{id}")).into_response())
        }
    }
}

/// 既定値と同じか空なら保存せず、既定値に任せる（既定値を見直したときに反映されるように）。
async fn save_prices(
    db: &mut sqlx::SqliteConnection,
    brand_id: i64,
    brand_name: &str,
    prices: &[Price],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM brand_prices WHERE brand_id = ?")
        .bind(brand_id)
        .execute(&mut *db)
        .await?;
    if prices == template_prices(brand_name) {
        return Ok(());
    }
    for price in prices {
        sqlx::query("INSERT INTO brand_prices (brand_id, grams, yen) VALUES (?, ?, ?)")
            .bind(brand_id)
            .bind(price.grams)
            .bind(price.yen)
            .execute(&mut *db)
            .await?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct DeleteForm {
    #[serde(default, deserialize_with = "empty_string_as_none")]
    move_to: Option<i64>,
    /// `1`なら、中のフレーバーも削除する。
    #[serde(default)]
    with_flavors: String,
}

/// ブランドを削除する。フレーバーがあれば、同じ台帳の別ブランドへ移してから削除する。
/// フレーバーごと消すと、それを使うミックスの記録まで壊れるため。
async fn delete(
    mut viewer: Viewer,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<DeleteForm>,
) -> Result<Response, AppError> {
    if !viewer.enter_item(&state, FIND_LEDGER, id).await? {
        return Ok(back_to(&viewer, "/brands"));
    }
    let with_flavors = form.with_flavors == "1";
    let target = match delete_brand(&state.db, id, form.move_to, with_flavors).await {
        Ok(true) => match form.move_to {
            Some(target) => format!("/brands/{target}"),
            None => "/brands".to_string(),
        },
        Ok(false) if with_flavors => format!("/brands/{id}/edit?delete_error=in_use"),
        Ok(false) => format!("/brands/{id}/edit?delete_error=failed"),
        Err(e) if is_unique_violation(&e) => format!("/brands/{id}/edit?delete_error=same_name"),
        Err(e) => return Err(e.into()),
    };
    Ok(Redirect::to(&target).into_response())
}

/// フレーバーが残っていて削除できなければ、何も変えずに`false`を返す。
async fn delete_brand(
    db: &sqlx::SqlitePool,
    id: i64,
    move_to: Option<i64>,
    with_flavors: bool,
) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    if let Some(target) = move_to {
        sqlx::query(
            "UPDATE flavors SET brand_id = ?1
             WHERE brand_id = ?2 AND EXISTS (
               SELECT 1 FROM brands a JOIN brands b ON a.ledger_id = b.ledger_id
               WHERE a.id = ?1 AND b.id = ?2 AND a.id <> b.id)",
        )
        .bind(target)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    } else if with_flavors {
        // ミックスで使用中のものがあれば、レシピを壊さないよう全体を取り消す。
        let (in_use,): (bool,) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
                            WHERE f.brand_id = ?)",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if in_use {
            return Ok(false);
        }
        sqlx::query(
            "DELETE FROM flavor_taste_categories
             WHERE flavor_id IN (SELECT id FROM flavors WHERE brand_id = ?)",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM flavors WHERE brand_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let deleted = sqlx::query(
        "DELETE FROM brands WHERE id = ?1
           AND NOT EXISTS (SELECT 1 FROM flavors WHERE brand_id = ?1)",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if deleted.rows_affected() == 0 {
        return Ok(false);
    }
    tx.commit().await?;
    Ok(true)
}
