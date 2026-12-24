use crate::state::AppState;
use tower_sessions::Session;

const SESSION_SHARED_TOKENS_KEY: &str = "shared_tokens";
const MAX_SHARED_TOKENS: usize = 50;

/// 共有URLを開いたログイン中ユーザーのセッションに、そのトークンを記録する。
pub async fn remember_token(session: &Session, token: &str) {
    let mut tokens: Vec<String> = session
        .get(SESSION_SHARED_TOKENS_KEY)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    if tokens.iter().any(|t| t == token) {
        return;
    }
    if tokens.len() >= MAX_SHARED_TOKENS {
        tokens.remove(0);
    }
    tokens.push(token.to_string());
    let _ = session.insert(SESSION_SHARED_TOKENS_KEY, tokens).await;
}

/// `viewer_id`が`owner_id`のデータを見てよいか。本人か、現在有効な共有URLを開いたことがある人だけ。
/// 毎回DBの現在のトークンと照合するため、再発行・停止すると即座に見られなくなる。
pub async fn can_view(session: &Session, state: &AppState, viewer_id: i64, owner_id: i64) -> bool {
    if viewer_id == owner_id {
        return true;
    }
    let current =
        sqlx::query_as::<_, (Option<String>,)>("SELECT share_token FROM users WHERE id = ?")
            .bind(owner_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .and_then(|(t,)| t);
    let Some(current) = current else {
        return false;
    };
    session
        .get::<Vec<String>>(SESSION_SHARED_TOKENS_KEY)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
        .contains(&current)
}
