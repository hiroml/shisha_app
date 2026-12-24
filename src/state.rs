use crate::google::GoogleConfig;
use crate::login_limit::LoginLimiter;
use sqlx::SqlitePool;

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub upload_dir: String,
    pub login_limiter: LoginLimiter,
    /// 未設定なら`None`（Googleログインは使えない）。
    pub google: Option<GoogleConfig>,
}
