use crate::state::AppState;
use tower_sessions::Session;

pub const SESSION_LEDGER_KEY: &str = "active_ledger_id";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Ledger {
    pub id: i64,
    pub owner_user_id: i64,
}

#[derive(sqlx::FromRow)]
pub struct LedgerOption {
    pub id: i64,
    pub name: String,
    pub active: bool,
    /// 編集メンバーとして参加している台帳なら、持ち主の表示名。
    pub owner_name: Option<String>,
}

/// 指定ユーザーの最初の台帳IDを返す。1件も無ければ作成する。
pub async fn ensure_default_ledger(state: &AppState, user_id: i64) -> Result<i64, sqlx::Error> {
    let first: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM ledgers WHERE owner_user_id = ? ORDER BY id LIMIT 1")
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?;
    match first {
        Some((id,)) => Ok(id),
        None => create(state, user_id, "マイコレクション").await,
    }
}

/// 台帳を、既定の味の系統つきで作成する。
pub async fn create(state: &AppState, user_id: i64, name: &str) -> Result<i64, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let id = sqlx::query("INSERT INTO ledgers (owner_user_id, name) VALUES (?, ?)")
        .bind(user_id)
        .bind(name)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    crate::taste_category::seed_defaults(&mut tx, id).await?;
    tx.commit().await?;
    Ok(id)
}

/// `user_id`が編集できる台帳（自分のもの、または編集メンバーになっているもの）なら返す。
pub async fn find_editable(
    state: &AppState,
    user_id: i64,
    ledger_id: i64,
) -> Result<Option<Ledger>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, owner_user_id FROM ledgers l
         WHERE id = ?1 AND (owner_user_id = ?2 OR EXISTS (
           SELECT 1 FROM ledger_members m WHERE m.ledger_id = l.id AND m.user_id = ?2))",
    )
    .bind(ledger_id)
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
}

/// 指定ユーザーが持つ台帳。`ledger_id`が未指定・無効なら最初の台帳。
pub async fn find_owned_or_first(
    state: &AppState,
    owner_id: i64,
    ledger_id: Option<i64>,
) -> Result<Ledger, sqlx::Error> {
    let first = ensure_default_ledger(state, owner_id).await?;
    sqlx::query_as(
        "SELECT id, owner_user_id FROM ledgers
         WHERE owner_user_id = ?1 AND id IN (?2, ?3) ORDER BY id = ?2 DESC LIMIT 1",
    )
    .bind(owner_id)
    .bind(ledger_id)
    .bind(first)
    .fetch_one(&state.db)
    .await
}

/// セッションに保存された「現在の台帳」。無効・未選択なら自分の最初の台帳。
/// 編集メンバーから外された場合も、ここで自分の台帳に戻る。
pub async fn active_ledger(
    session: &Session,
    state: &AppState,
    user_id: i64,
) -> Result<Ledger, sqlx::Error> {
    if let Ok(Some(id)) = session.get::<i64>(SESSION_LEDGER_KEY).await {
        if let Some(ledger) = find_editable(state, user_id, id).await? {
            return Ok(ledger);
        }
    }
    find_owned_or_first(state, user_id, None).await
}

/// 切り替え用の一覧。`with_joined`なら、編集メンバーになっている台帳も後ろに付ける。
pub async fn ledger_options(
    state: &AppState,
    user_id: i64,
    active_id: i64,
    with_joined: bool,
) -> Result<Vec<LedgerOption>, sqlx::Error> {
    sqlx::query_as(
        "SELECT l.id, l.name, l.id = ?2 AS active,
                CASE WHEN l.owner_user_id <> ?1 THEN u.display_name END AS owner_name
         FROM ledgers l JOIN users u ON u.id = l.owner_user_id
         WHERE l.owner_user_id = ?1 OR (?3 AND EXISTS (
           SELECT 1 FROM ledger_members m WHERE m.ledger_id = l.id AND m.user_id = ?1))
         ORDER BY l.owner_user_id <> ?1, l.id",
    )
    .bind(user_id)
    .bind(active_id)
    .bind(with_joined)
    .fetch_all(&state.db)
    .await
}
