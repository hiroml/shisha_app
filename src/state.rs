use crate::login_limit::LoginLimiter;
use sqlx::SqlitePool;

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub upload_dir: String,
    pub login_limiter: LoginLimiter,
}
