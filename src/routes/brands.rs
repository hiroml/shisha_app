use crate::auth::CurrentUser;
use crate::image_upload::save_uploaded_image;
use crate::models::Brand;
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
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    user_id: Option<i64>,
}

#[derive(Template)]
#[template(path = "brands_list.html")]
struct BrandsListTemplate {
    display_name: String,
    brands: Vec<Brand>,
    owner_display_name: Option<String>,
}

async fn list(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> impl IntoResponse {
    let target_user_id = query.user_id.unwrap_or(current_user.id);
    let is_own = target_user_id == current_user.id;

    let brands = sqlx::query_as::<_, Brand>(
        "SELECT id, owner_user_id, name, logo_image_path FROM brands WHERE owner_user_id = ? ORDER BY name",
    )
    .bind(target_user_id)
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
    }
}

#[derive(Template)]
#[template(path = "brand_new.html")]
struct BrandNewTemplate {
    display_name: String,
    error: Option<String>,
    name: String,
}

async fn new_form(current_user: CurrentUser) -> impl IntoResponse {
    BrandNewTemplate {
        display_name: current_user.display_name,
        error: None,
        name: String::new(),
    }
}

async fn create(
    current_user: CurrentUser,
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    let mut name = String::new();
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
            Some("logo") => match save_uploaded_image(field, &state.upload_dir, "brands").await {
                Ok(Some(uploaded)) => logo_path = Some(uploaded.relative_path),
                Ok(None) => {}
                Err(e) => upload_error = Some(e),
            },
            _ => {}
        }
    }

    let name = name.trim().to_string();
    if name.is_empty() {
        return BrandNewTemplate {
            display_name: current_user.display_name,
            error: Some("ブランド名を入力してください。".to_string()),
            name,
        }
        .into_response();
    }
    if let Some(e) = upload_error {
        return BrandNewTemplate {
            display_name: current_user.display_name,
            error: Some(e),
            name,
        }
        .into_response();
    }

    let result =
        sqlx::query("INSERT INTO brands (owner_user_id, name, logo_image_path) VALUES (?, ?, ?)")
            .bind(current_user.id)
            .bind(&name)
            .bind(&logo_path)
            .execute(&state.db)
            .await;

    match result {
        Ok(res) => Redirect::to(&format!("/brands/{}", res.last_insert_rowid())).into_response(),
        Err(_) => BrandNewTemplate {
            display_name: current_user.display_name,
            error: Some("そのブランド名は既に登録されています。".to_string()),
            name,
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
    remaining_level: i64,
}

impl FlavorSummary {
    fn kind_label(&self) -> &'static str {
        crate::models::FlavorKind::from_str_opt(&self.flavor_kind)
            .map(|k| k.label_ja())
            .unwrap_or("-")
    }

    fn remaining_label(&self) -> &'static str {
        crate::models::RemainingLevel::from_i64(self.remaining_level).label_ja()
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
        "SELECT id, owner_user_id, name, logo_image_path FROM brands WHERE id = ?",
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
        "SELECT id, name, box_image_path, flavor_kind, remaining_level FROM flavors WHERE brand_id = ? ORDER BY name",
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
