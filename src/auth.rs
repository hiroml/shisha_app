use crate::state::AppState;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{FromRequestParts, OptionalFromRequestParts};
use axum::http::request::Parts;
use axum::response::Redirect;
use std::convert::Infallible;
use tower_sessions::Session;

pub const SESSION_USER_ID_KEY: &str = "user_id";
/// ログイン後に開く画面。このアプリが決めたパスだけを入れる。
pub const SESSION_AFTER_LOGIN_KEY: &str = "after_login";

pub fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let salt = SaltString::generate(&mut OsRng);
    Ok(Argon2::default()
        .hash_password(password.as_bytes(), &salt)?
        .to_string())
}

pub fn verify_password(password: &str, password_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(password_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

#[derive(Clone, sqlx::FromRow)]
pub struct CurrentUser {
    pub id: i64,
    #[allow(dead_code)]
    pub username: String,
    pub display_name: String,
    pub is_admin: bool,
    pub avatar_image_path: Option<String>,
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = Redirect;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let session = Session::from_request_parts(parts, state)
            .await
            .map_err(|_| Redirect::to("/login"))?;

        let user_id: i64 = session
            .get(SESSION_USER_ID_KEY)
            .await
            .map_err(|_| Redirect::to("/login"))?
            .ok_or_else(|| Redirect::to("/login"))?;

        sqlx::query_as::<_, CurrentUser>(
            "SELECT id, username, display_name, is_admin, avatar_image_path FROM users WHERE id = ?",
        )
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| Redirect::to("/login"))?
        .ok_or_else(|| Redirect::to("/login"))
    }
}

/// ログインしていなくても開けるページ用（`Option<CurrentUser>`）。
impl OptionalFromRequestParts<AppState> for CurrentUser {
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Option<Self>, Self::Rejection> {
        Ok(
            <Self as FromRequestParts<AppState>>::from_request_parts(parts, state)
                .await
                .ok(),
        )
    }
}
