use crate::auth::CurrentUser;
use crate::image_upload::save_uploaded_image;
use crate::models::{none_if_empty, Brand};
use crate::state::AppState;
use askama::Template;
use askama_axum::IntoResponse;
use axum::extract::{Multipart, Path, Query, State};
use axum::response::Redirect;
use axum::routing::get;
use axum::Router;
use serde::Deserialize;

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
    user_id: Option<i64>,
    #[serde(default)]
    pick_for: String,
}

#[derive(Template)]
#[template(path = "brands_list.html")]
struct BrandsListTemplate {
    display_name: String,
    brands: Vec<Brand>,
    owner_display_name: Option<String>,
    q: String,
    region: String,
    pick_for: String,
}

async fn list(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> impl IntoResponse {
    let target_user_id = query.user_id.unwrap_or(current_user.id);
    let is_own = target_user_id == current_user.id;

    let q_trim = query.q.trim().to_string();
    let like = format!("%{q_trim}%");
    let region_trim = query.region.trim().to_string();
    let region_like = format!("%{region_trim}%");

    let brands = sqlx::query_as::<_, Brand>(
        "SELECT id, owner_user_id, name, logo_image_path, region, reading FROM brands
         WHERE owner_user_id = ?
           AND (? = '' OR name LIKE ? OR reading LIKE ?)
           AND (? = '' OR region LIKE ?)
         ORDER BY name",
    )
    .bind(target_user_id)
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
        brands,
        owner_display_name,
        q: query.q,
        region: query.region,
        pick_for: query.pick_for,
    }
}

#[derive(Template)]
#[template(path = "brand_new.html")]
struct BrandNewTemplate {
    display_name: String,
    error: Option<String>,
    name: String,
    region: String,
    reading: String,
}

async fn new_form(current_user: CurrentUser) -> impl IntoResponse {
    BrandNewTemplate {
        display_name: current_user.display_name,
        error: None,
        name: String::new(),
        region: String::new(),
        reading: String::new(),
    }
}

async fn create(
    current_user: CurrentUser,
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    let mut name = String::new();
    let mut region = String::new();
    let mut reading = String::new();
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

    if name.is_empty() {
        return BrandNewTemplate {
            display_name: current_user.display_name,
            error: Some("ブランド名を入力してください。".to_string()),
            name,
            region,
            reading,
        }
        .into_response();
    }
    if let Some(e) = upload_error {
        return BrandNewTemplate {
            display_name: current_user.display_name,
            error: Some(e),
            name,
            region,
            reading,
        }
        .into_response();
    }

    let result = sqlx::query(
        "INSERT INTO brands (owner_user_id, name, logo_image_path, region, reading) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(current_user.id)
    .bind(&name)
    .bind(&logo_path)
    .bind(&region_opt)
    .bind(&reading_opt)
    .execute(&state.db)
    .await;

    match result {
        Ok(res) => Redirect::to(&format!("/brands/{}", res.last_insert_rowid())).into_response(),
        Err(_) => BrandNewTemplate {
            display_name: current_user.display_name,
            error: Some("そのブランド名は既に登録されています。".to_string()),
            name,
            region,
            reading,
        }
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
        "SELECT id, owner_user_id, name, logo_image_path, region, reading FROM brands WHERE id = ?",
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
    brand: Brand,
}

async fn edit_form(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let brand = sqlx::query_as::<_, Brand>(
        "SELECT id, owner_user_id, name, logo_image_path, region, reading FROM brands WHERE id = ?",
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

    BrandEditTemplate {
        display_name: current_user.display_name,
        brand,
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

    let mut region = String::new();
    let mut reading = String::new();
    let mut remove_logo = false;
    let mut new_logo_path: Option<String> = None;

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(_) => break,
        };
        match field.name() {
            Some("region") => region = field.text().await.unwrap_or_default(),
            Some("reading") => reading = field.text().await.unwrap_or_default(),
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

    let _ = sqlx::query(
        "UPDATE brands SET region = ?, reading = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(none_if_empty(&region))
    .bind(none_if_empty(&reading))
    .bind(id)
    .execute(&state.db)
    .await;

    Redirect::to(&format!("/brands/{id}"))
}
