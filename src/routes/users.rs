use crate::access::Viewer;
use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::image_upload::save_uploaded_image;
use crate::ledger::LedgerOption;
use crate::models::none_if_empty;
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Multipart, Path, Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users", get(list))
        .route("/users/{id}", get(show))
        .route("/profile/edit", get(edit_form).post(update))
        .route("/profile/share", post(issue_share_token))
        .route("/profile/share/stop", post(stop_sharing))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct UserRow {
    id: i64,
    username: String,
    display_name: String,
    created_at: String,
    flavor_count: i64,
    is_admin: bool,
}

#[derive(Template, WebTemplate)]
#[template(path = "users_list.html")]
struct UsersListTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    users: Vec<UserRow>,
    admin_count: usize,
}

async fn list(
    current_user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Response, AppError> {
    if !current_user.is_admin {
        return Ok(Redirect::to("/").into_response());
    }
    let users = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, display_name, date(created_at, '+9 hours') AS created_at, is_admin,
                (SELECT COUNT(*) FROM flavors WHERE owner_user_id = users.id) AS flavor_count
         FROM users ORDER BY display_name",
    )
    .fetch_all(&state.db)
    .await?;

    let admin_count = users.iter().filter(|u| u.is_admin).count();
    Ok(UsersListTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        users,
        admin_count,
    }
    .into_response())
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct UserProfileRow {
    display_name: String,
    bio: Option<String>,
    avatar_image_path: Option<String>,
    share_token: Option<String>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct RecentFlavor {
    id: i64,
    name: String,
    box_image_path: Option<String>,
}

#[derive(Template, WebTemplate)]
#[template(path = "user_show.html")]
struct UserShowTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    profile_display_name: String,
    bio: Option<String>,
    avatar_image_path: Option<String>,
    brand_count: i64,
    flavor_count: i64,
    mix_count: i64,
    recent_flavors: Vec<RecentFlavor>,
    share_token: Option<String>,
}

async fn show(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    // 他の人のコレクションは共有URL(`/u/{token}`)から見る。
    if id != current_user.id {
        return Ok(Redirect::to("/").into_response());
    }
    let user = sqlx::query_as::<_, UserProfileRow>(
        "SELECT display_name, bio, avatar_image_path, share_token FROM users WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;

    let Some(user) = user else {
        return Ok(Redirect::to("/").into_response());
    };

    let brand_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM brands WHERE owner_user_id = ?")
        .bind(id)
        .fetch_one(&state.db)
        .await?;
    let flavor_count: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM flavors WHERE owner_user_id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await?;
    let mix_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM mixes WHERE owner_user_id = ?")
        .bind(id)
        .fetch_one(&state.db)
        .await?;

    let recent_flavors = sqlx::query_as::<_, RecentFlavor>(
        "SELECT id, name, box_image_path FROM flavors WHERE owner_user_id = ?
         ORDER BY updated_at DESC LIMIT 6",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;

    Ok(UserShowTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        current_user_is_admin: current_user.is_admin,
        profile_display_name: user.display_name,
        bio: user.bio,
        avatar_image_path: user.avatar_image_path,
        brand_count: brand_count.0,
        flavor_count: flavor_count.0,
        mix_count: mix_count.0,
        recent_flavors,
        share_token: user.share_token,
    }
    .into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "profile_edit.html")]
struct ProfileEditTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    bio: Option<String>,
    avatar_image_path: Option<String>,
    google_enabled: bool,
    google_linked: bool,
    error: Option<String>,
    has_password: bool,
}

const GOOGLE_IN_USE: &str = "そのGoogleアカウントは、別のユーザーと連携済みです。";

#[derive(Deserialize)]
struct ProfileEditQuery {
    #[serde(default)]
    google: String,
}

async fn edit_form(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<ProfileEditQuery>,
) -> Result<Response, AppError> {
    let error = (query.google == "in_use").then(|| GOOGLE_IN_USE.to_string());
    Ok(edit_page(current_user, &state, error)
        .await?
        .into_response())
}

async fn edit_page(
    current_user: CurrentUser,
    state: &AppState,
    error: Option<String>,
) -> Result<ProfileEditTemplate, AppError> {
    let row = sqlx::query_as::<_, (Option<String>, Option<String>, bool, bool)>(
        "SELECT bio, avatar_image_path, google_sub IS NOT NULL, password_hash <> '' FROM users WHERE id = ?",
    )
    .bind(current_user.id)
    .fetch_optional(&state.db)
    .await?;

    let (bio, avatar_image_path, google_linked, has_password) =
        row.unwrap_or((None, None, false, true));

    Ok(ProfileEditTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        bio,
        avatar_image_path,
        google_enabled: state.google.is_some(),
        google_linked,
        error,
        has_password,
    })
}

async fn update(
    current_user: CurrentUser,
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Response, AppError> {
    let mut bio = String::new();
    let mut remove_avatar = false;
    let mut new_avatar_path: Option<String> = None;
    let mut upload_error: Option<String> = None;

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(_) => break,
        };
        match field.name() {
            Some("bio") => bio = field.text().await.unwrap_or_default(),
            Some("remove_avatar") => remove_avatar = true,
            Some("avatar") => {
                match save_uploaded_image(field, &state.upload_dir, "avatars").await {
                    Ok(Some(uploaded)) => new_avatar_path = Some(uploaded.relative_path),
                    Ok(None) => {}
                    Err(e) => upload_error = Some(e),
                }
            }
            _ => {}
        }
    }

    if let Some(error) = upload_error {
        let mut page = edit_page(current_user, &state, Some(error)).await?;
        page.bio = Some(bio);
        return Ok(page.into_response());
    }
    if new_avatar_path.is_some() || remove_avatar {
        sqlx::query("UPDATE users SET avatar_image_path = ? WHERE id = ?")
            .bind(&new_avatar_path)
            .bind(current_user.id)
            .execute(&state.db)
            .await?;
    }

    sqlx::query("UPDATE users SET bio = ? WHERE id = ?")
        .bind(none_if_empty(&bio))
        .bind(current_user.id)
        .execute(&state.db)
        .await?;

    Ok(Redirect::to(&format!("/users/{}", current_user.id)).into_response())
}

/// 共有URLを新しく発行する。既にあれば作り直し、以前のURLは無効になる。
async fn issue_share_token(
    current_user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Redirect, AppError> {
    set_share_token(
        &state,
        current_user.id,
        Some(uuid::Uuid::new_v4().simple().to_string()),
    )
    .await
}

async fn stop_sharing(
    current_user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Redirect, AppError> {
    set_share_token(&state, current_user.id, None).await
}

async fn set_share_token(
    state: &AppState,
    user_id: i64,
    token: Option<String>,
) -> Result<Redirect, AppError> {
    sqlx::query("UPDATE users SET share_token = ? WHERE id = ?")
        .bind(token)
        .bind(user_id)
        .execute(&state.db)
        .await?;
    Ok(Redirect::to(&format!("/users/{user_id}")))
}

#[derive(sqlx::FromRow)]
struct SharedMix {
    id: i64,
    name: String,
    flavor_names: Option<String>,
}

#[derive(Template, WebTemplate)]
#[template(path = "shared_profile.html")]
struct SharedProfileTemplate {
    viewer: Viewer,
    ledgers: Vec<LedgerOption>,
    ledger_switch_redirect: &'static str,
    bio: Option<String>,
    avatar_image_path: Option<String>,
    brand_count: i64,
    flavor_count: i64,
    mix_count: i64,
    recent_flavors: Vec<RecentFlavor>,
    recent_mixes: Vec<SharedMix>,
}

/// 共有URLの入口。ログインしていなくても閲覧できる。
pub(super) async fn shared(
    viewer: Viewer,
    State(state): State<AppState>,
) -> Result<Response, AppError> {
    let ledger = &viewer.ledger;
    let (bio, avatar_image_path): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT bio, avatar_image_path FROM users WHERE id = ?")
            .bind(ledger.owner_user_id)
            .fetch_one(&state.db)
            .await?;
    let (brand_count, flavor_count, mix_count): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM brands WHERE ledger_id = ?1),
                (SELECT COUNT(*) FROM flavors WHERE ledger_id = ?1),
                (SELECT COUNT(*) FROM mixes WHERE ledger_id = ?1 AND is_public = 1)",
    )
    .bind(ledger.id)
    .fetch_one(&state.db)
    .await?;
    let recent_flavors = sqlx::query_as::<_, RecentFlavor>(
        "SELECT id, name, box_image_path FROM flavors WHERE ledger_id = ?
         ORDER BY updated_at DESC, id DESC LIMIT 12",
    )
    .bind(ledger.id)
    .fetch_all(&state.db)
    .await?;
    let recent_mixes = sqlx::query_as::<_, SharedMix>(
        "SELECT m.id, m.name,
                (SELECT GROUP_CONCAT(f.name, ' × ') FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
                 WHERE mf.mix_id = m.id) AS flavor_names
         FROM mixes m WHERE m.ledger_id = ? AND m.is_public = 1 ORDER BY m.updated_at DESC, m.id DESC LIMIT 6",
    )
    .bind(ledger.id)
    .fetch_all(&state.db)
    .await?;

    Ok(SharedProfileTemplate {
        ledgers: viewer.ledgers(&state).await?,
        ledger_switch_redirect: "",
        viewer,
        bio,
        avatar_image_path,
        brand_count,
        flavor_count,
        mix_count,
        recent_flavors,
        recent_mixes,
    }
    .into_response())
}
