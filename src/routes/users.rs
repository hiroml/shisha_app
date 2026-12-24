use crate::access;
use crate::auth::CurrentUser;
use crate::image_upload::save_uploaded_image;
use crate::ledger::{self, LedgerOption};
use crate::models::{empty_string_as_none, none_if_empty, remaining_band, Brand, FlavorKind};
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use tower_sessions::Session;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users", get(list))
        .route("/users/{id}", get(show))
        .route("/u/{token}", get(shared))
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
}

async fn list(current_user: CurrentUser, State(state): State<AppState>) -> impl IntoResponse {
    if !current_user.is_admin {
        return Redirect::to("/").into_response();
    }
    let users = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, display_name, date(created_at, '+9 hours') AS created_at, is_admin,
                (SELECT COUNT(*) FROM flavors WHERE owner_user_id = users.id) AS flavor_count
         FROM users ORDER BY display_name",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    UsersListTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        users,
    }
    .into_response()
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct UserProfileRow {
    id: i64,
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
    profile_user_id: i64,
    profile_display_name: String,
    bio: Option<String>,
    avatar_image_path: Option<String>,
    brand_count: i64,
    flavor_count: i64,
    mix_count: i64,
    recent_flavors: Vec<RecentFlavor>,
    is_self: bool,
    share_token: Option<String>,
}

async fn show(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    if !access::can_view(&session, &state, current_user.id, id).await {
        return Redirect::to("/").into_response();
    }
    let is_self = id == current_user.id;
    let user = sqlx::query_as::<_, UserProfileRow>(
        "SELECT id, display_name, bio, avatar_image_path, share_token FROM users WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some(user) = user else {
        return Redirect::to("/").into_response();
    };

    let brand_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM brands WHERE owner_user_id = ?")
        .bind(id)
        .fetch_one(&state.db)
        .await
        .unwrap_or((0,));
    let flavor_count: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM flavors WHERE owner_user_id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await
            .unwrap_or((0,));
    let mix_count: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM mixes WHERE owner_user_id = ? AND (is_public = 1 OR ?)",
    )
    .bind(id)
    .bind(is_self)
    .fetch_one(&state.db)
    .await
    .unwrap_or((0,));

    let recent_flavors = sqlx::query_as::<_, RecentFlavor>(
        "SELECT id, name, box_image_path FROM flavors WHERE owner_user_id = ?
         ORDER BY updated_at DESC LIMIT 6",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    UserShowTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        current_user_is_admin: current_user.is_admin,
        profile_user_id: user.id,
        profile_display_name: user.display_name,
        bio: user.bio,
        avatar_image_path: user.avatar_image_path,
        brand_count: brand_count.0,
        flavor_count: flavor_count.0,
        mix_count: mix_count.0,
        recent_flavors,
        is_self,
        share_token: user.share_token.filter(|_| is_self),
    }
    .into_response()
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
    google_in_use: bool,
    has_password: bool,
}

#[derive(Deserialize)]
struct ProfileEditQuery {
    #[serde(default)]
    google: String,
}

async fn edit_form(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<ProfileEditQuery>,
) -> impl IntoResponse {
    let row = sqlx::query_as::<_, (Option<String>, Option<String>, bool, bool)>(
        "SELECT bio, avatar_image_path, google_sub IS NOT NULL, password_hash <> '' FROM users WHERE id = ?",
    )
    .bind(current_user.id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let (bio, avatar_image_path, google_linked, has_password) =
        row.unwrap_or((None, None, false, true));

    ProfileEditTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        bio,
        avatar_image_path,
        google_enabled: state.google.is_some(),
        google_linked,
        google_in_use: query.google == "in_use",
        has_password,
    }
}

async fn update(
    current_user: CurrentUser,
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    let mut bio = String::new();
    let mut remove_avatar = false;
    let mut new_avatar_path: Option<String> = None;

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
                    Err(e) => tracing::warn!("avatar update failed: {e}"),
                }
            }
            _ => {}
        }
    }

    if new_avatar_path.is_some() || remove_avatar {
        let _ = sqlx::query("UPDATE users SET avatar_image_path = ? WHERE id = ?")
            .bind(&new_avatar_path)
            .bind(current_user.id)
            .execute(&state.db)
            .await;
    }

    let _ = sqlx::query("UPDATE users SET bio = ? WHERE id = ?")
        .bind(none_if_empty(&bio))
        .bind(current_user.id)
        .execute(&state.db)
        .await;

    Redirect::to(&format!("/users/{}", current_user.id))
}

/// 共有URLを新しく発行する。既にあれば作り直し、以前のURLは無効になる。
async fn issue_share_token(
    current_user: CurrentUser,
    State(state): State<AppState>,
) -> impl IntoResponse {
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
) -> impl IntoResponse {
    set_share_token(&state, current_user.id, None).await
}

async fn set_share_token(state: &AppState, user_id: i64, token: Option<String>) -> Redirect {
    if let Err(e) = sqlx::query("UPDATE users SET share_token = ? WHERE id = ?")
        .bind(token)
        .bind(user_id)
        .execute(&state.db)
        .await
    {
        tracing::error!("updating share token failed: {e}");
    }
    Redirect::to(&format!("/users/{user_id}"))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct SharedFlavor {
    id: i64,
    name: String,
    brand_name: String,
    box_image_path: Option<String>,
    flavor_kind: String,
    remaining_percent: f64,
}

impl SharedFlavor {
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

#[derive(Debug, Clone, sqlx::FromRow)]
struct SharedMix {
    id: i64,
    name: String,
    flavor_names: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SharedQuery {
    #[serde(default, deserialize_with = "empty_string_as_none")]
    ledger_id: Option<i64>,
}

#[derive(Template, WebTemplate)]
#[template(path = "shared_profile.html")]
struct SharedProfileTemplate {
    logged_in: bool,
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    token: String,
    profile_user_id: i64,
    profile_display_name: String,
    bio: Option<String>,
    avatar_image_path: Option<String>,
    ledgers: Vec<LedgerOption>,
    brands: Vec<Brand>,
    flavors: Vec<SharedFlavor>,
    mixes: Vec<SharedMix>,
}

/// 共有URL。ログインしていなくても閲覧できる（メモやコメントは表示しない）。
/// ログイン中なら、以後この人の詳細画面・一覧も見られるようになる。
async fn shared(
    current_user: Option<CurrentUser>,
    State(state): State<AppState>,
    session: Session,
    Path(token): Path<String>,
    Query(query): Query<SharedQuery>,
) -> axum::response::Response {
    let owner = sqlx::query_as::<_, UserProfileRow>(
        "SELECT id, display_name, bio, avatar_image_path, share_token FROM users WHERE share_token = ?",
    )
    .bind(&token)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let Some(owner) = owner else {
        return (
            StatusCode::NOT_FOUND,
            "この共有URLは無効です。発行した人に新しいURLを確認してください。",
        )
            .into_response();
    };
    if current_user.is_some() {
        access::remember_token(&session, &token).await;
    }

    let ledger_id =
        ledger::resolve_target_ledger_id(&session, &state, owner.id, false, query.ledger_id).await;
    let ledgers = ledger::ledger_options(&state, owner.id, ledger_id).await;

    let mut brands = sqlx::query_as::<_, Brand>(
        "SELECT id, owner_user_id, name, logo_image_path, region, reading, primary_kind, description
         FROM brands WHERE ledger_id = ? ORDER BY name",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    brands.sort_by_key(Brand::kind_rank);
    let flavors = sqlx::query_as::<_, SharedFlavor>(
        "SELECT f.id, f.name, b.name AS brand_name, f.box_image_path, f.flavor_kind, f.remaining_percent
         FROM flavors f JOIN brands b ON b.id = f.brand_id WHERE f.ledger_id = ? ORDER BY b.name, f.name",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let mixes = sqlx::query_as::<_, SharedMix>(
        "SELECT m.id, m.name,
                (SELECT GROUP_CONCAT(f.name, ' × ') FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
                 WHERE mf.mix_id = m.id) AS flavor_names
         FROM mixes m WHERE m.ledger_id = ? AND m.is_public = 1 ORDER BY m.name",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let logged_in = current_user.is_some();
    let (display_name, current_user_id, current_user_avatar, current_user_is_admin) =
        match current_user {
            Some(u) => (u.display_name, u.id, u.avatar_image_path, u.is_admin),
            None => (String::new(), 0, None, false),
        };
    let page = SharedProfileTemplate {
        logged_in,
        display_name,
        current_user_id,
        current_user_avatar,
        current_user_is_admin,
        token,
        profile_user_id: owner.id,
        profile_display_name: owner.display_name,
        bio: owner.bio,
        avatar_image_path: owner.avatar_image_path,
        ledgers,
        brands,
        flavors,
        mixes,
    };
    ([("x-robots-tag", "noindex")], page).into_response()
}
