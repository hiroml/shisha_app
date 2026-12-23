use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use std::str::FromStr;

pub async fn init_pool() -> Result<SqlitePool, sqlx::Error> {
    let db_url =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://data/shisha.db".to_string());
    let options = SqliteConnectOptions::from_str(&db_url)?.create_if_missing(true);
    if let Some(dir) = options.clone().get_filename().parent() {
        std::fs::create_dir_all(dir).map_err(sqlx::Error::Io)?;
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}
