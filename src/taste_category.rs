use crate::state::AppState;

pub const DEFAULT_CATEGORY_NAMES: [&str; 8] = [
    "柑橘",
    "果物",
    "トロピカル",
    "香水",
    "お花",
    "清涼感",
    "お菓子",
    "お茶",
];

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TasteCategory {
    pub id: i64,
    pub name: String,
}

pub async fn list_for_ledger(
    state: &AppState,
    ledger_id: i64,
) -> Result<Vec<TasteCategory>, sqlx::Error> {
    sqlx::query_as::<_, TasteCategory>(
        "SELECT id, name FROM taste_categories WHERE ledger_id = ? ORDER BY sort_order, id",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
}

/// 新しく作成された台帳に、既定の味の系統（柑橘〜お茶の8種）を登録する。
pub async fn seed_defaults(
    db: &mut sqlx::SqliteConnection,
    ledger_id: i64,
) -> Result<(), sqlx::Error> {
    for (i, name) in DEFAULT_CATEGORY_NAMES.iter().enumerate() {
        sqlx::query(
            "INSERT OR IGNORE INTO taste_categories (ledger_id, name, sort_order) VALUES (?, ?, ?)",
        )
        .bind(ledger_id)
        .bind(name)
        .bind(i as i64)
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}
