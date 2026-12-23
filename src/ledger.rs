use crate::state::AppState;
use tower_sessions::Session;

pub const SESSION_LEDGER_KEY: &str = "active_ledger_id";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Ledger {
    pub id: i64,
    #[allow(dead_code)]
    pub owner_user_id: i64,
    pub name: String,
}

pub struct LedgerOption {
    pub id: i64,
    pub name: String,
    pub active: bool,
}

/// 指定ユーザーの台帳一覧（作成順）。1件も無い場合は自動で作成してから返す。
pub async fn list_ledgers(state: &AppState, user_id: i64) -> Vec<Ledger> {
    let ledgers = sqlx::query_as::<_, Ledger>(
        "SELECT id, owner_user_id, name FROM ledgers WHERE owner_user_id = ? ORDER BY id",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    if !ledgers.is_empty() {
        return ledgers;
    }

    ensure_default_ledger(state, user_id).await;
    sqlx::query_as::<_, Ledger>(
        "SELECT id, owner_user_id, name FROM ledgers WHERE owner_user_id = ? ORDER BY id",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default()
}

/// 指定ユーザーの最初の台帳IDを返す。1件も無ければ作成する。
pub async fn ensure_default_ledger(state: &AppState, user_id: i64) -> i64 {
    if let Some((id,)) = sqlx::query_as::<_, (i64,)>(
        "SELECT id FROM ledgers WHERE owner_user_id = ? ORDER BY id LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    {
        return id;
    }
    let new_id =
        sqlx::query("INSERT INTO ledgers (owner_user_id, name) VALUES (?, 'マイコレクション')")
            .bind(user_id)
            .execute(&state.db)
            .await
            .map(|res| res.last_insert_rowid())
            .unwrap_or(0);
    if new_id > 0 {
        crate::taste_category::seed_defaults(state, new_id).await;
    }
    new_id
}

/// セッションに保存された自分の「現在の台帳」ID。無効/未選択なら最初の台帳にフォールバックする。
pub async fn active_ledger_id(session: &Session, state: &AppState, user_id: i64) -> i64 {
    if let Ok(Some(id)) = session.get::<i64>(SESSION_LEDGER_KEY).await {
        let valid = sqlx::query_as::<_, (i64,)>(
            "SELECT id FROM ledgers WHERE id = ? AND owner_user_id = ?",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
        if let Some((id,)) = valid {
            return id;
        }
    }
    ensure_default_ledger(state, user_id).await
}

/// 一覧・作成系ハンドラが参照すべき対象台帳IDを決定する。
/// 自分のデータなら常にセッションの現在台帳、他ユーザー閲覧ならクエリの`ledger_id`
/// （無効/未指定ならそのユーザーの最初の台帳）を使う。
pub async fn resolve_target_ledger_id(
    session: &Session,
    state: &AppState,
    target_user_id: i64,
    is_own: bool,
    requested_ledger_id: Option<i64>,
) -> i64 {
    if is_own {
        return active_ledger_id(session, state, target_user_id).await;
    }
    if let Some(id) = requested_ledger_id {
        let valid = sqlx::query_as::<_, (i64,)>(
            "SELECT id FROM ledgers WHERE id = ? AND owner_user_id = ?",
        )
        .bind(id)
        .bind(target_user_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
        if let Some((id,)) = valid {
            return id;
        }
    }
    ensure_default_ledger(state, target_user_id).await
}

pub async fn ledger_options(state: &AppState, user_id: i64, active_id: i64) -> Vec<LedgerOption> {
    list_ledgers(state, user_id)
        .await
        .into_iter()
        .map(|l| LedgerOption {
            active: l.id == active_id,
            id: l.id,
            name: l.name,
        })
        .collect()
}
