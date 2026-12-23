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
    bootstrap_admin(&pool).await?;
    Ok(pool)
}

/// 管理者が1人もいない場合、最も古いユーザーを管理者に昇格させる。
/// アプリ起動時（既存DB向け）と、ユーザー登録直後（新規DB向け）の両方で呼び出す。
pub async fn bootstrap_admin(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE users SET is_admin = 1
         WHERE id = (SELECT MIN(id) FROM users)
           AND NOT EXISTS (SELECT 1 FROM users WHERE is_admin = 1)",
    )
    .execute(pool)
    .await?;
    Ok(())
}
