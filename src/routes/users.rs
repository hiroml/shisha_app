use crate::auth::CurrentUser;
use crate::image_upload::save_uploaded_image;
use crate::models::none_if_empty;
use crate::state::AppState;
use askama::Template;
use askama_axum::IntoResponse;
use axum::extract::{Multipart, Path, State};
use axum::response::Redirect;
use axum::routing::get;
use axum::Router;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users", get(list))
        .route("/users/:id", get(show))
        .route("/profile/edit", get(edit_form).post(update))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct UserRow {
    id: i64,
    display_name: String,
}

#[derive(Template)]
#[template(path = "users_list.html")]
struct UsersListTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    users: Vec<UserRow>,
}

async fn list(current_user: CurrentUser, State(state): State<AppState>) -> impl IntoResponse {
    let users =
        sqlx::query_as::<_, UserRow>("SELECT id, display_name FROM users ORDER BY display_name")
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();

    UsersListTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        users,
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct UserProfileRow {
    id: i64,
    display_name: String,
    bio: Option<String>,
    avatar_image_path: Option<String>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct RecentFlavor {
    id: i64,
    name: String,
    box_image_path: Option<String>,
}

#[derive(Template)]
#[template(path = "user_show.html")]
struct UserShowTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    profile_user_id: i64,
    profile_display_name: String,
    bio: Option<String>,
    avatar_image_path: Option<String>,
    brand_count: i64,
    flavor_count: i64,
    mix_count: i64,
    recent_flavors: Vec<RecentFlavor>,
    is_self: bool,
}

async fn show(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let user = sqlx::query_as::<_, UserProfileRow>(
        "SELECT id, display_name, bio, avatar_image_path FROM users WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some(user) = user else {
        return Redirect::to("/users").into_response();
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
    let mix_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM mixes WHERE owner_user_id = ?")
        .bind(id)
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
        profile_user_id: user.id,
        profile_display_name: user.display_name,
        bio: user.bio,
        avatar_image_path: user.avatar_image_path,
        brand_count: brand_count.0,
        flavor_count: flavor_count.0,
        mix_count: mix_count.0,
        recent_flavors,
        is_self: user.id == current_user.id,
    }
    .into_response()
}

#[derive(Template)]
#[template(path = "profile_edit.html")]
struct ProfileEditTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    bio: Option<String>,
    avatar_image_path: Option<String>,
}

async fn edit_form(current_user: CurrentUser, State(state): State<AppState>) -> impl IntoResponse {
    let row = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "SELECT bio, avatar_image_path FROM users WHERE id = ?",
    )
    .bind(current_user.id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let (bio, avatar_image_path) = row.unwrap_or((None, None));

    ProfileEditTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        bio,
        avatar_image_path,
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
