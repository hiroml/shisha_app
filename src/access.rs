use crate::auth::CurrentUser;
use crate::error::{not_found, AppError};
use crate::ledger::{self, Ledger, LedgerOption};
use crate::state::AppState;
use axum::extract::{FromRequestParts, RawPathParams};
use axum::http::request::Parts;
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;
use tower_sessions::Session;

/// 共有URL(`/u/{token}`)の持ち主。
pub struct Shared {
    pub token: String,
    pub owner_id: i64,
    pub owner_name: String,
}

/// 台帳の画面を「誰が・どの台帳を・どの権限で」開いているか。
///
/// 同じハンドラとテンプレートを、普段の画面(`/brands`など、ログイン必須・編集可)と
/// 共有画面(`/u/{token}/brands`など、ログイン不要・閲覧のみ)の両方で使う。
pub struct Viewer {
    pub user: Option<CurrentUser>,
    pub shared: Option<Shared>,
    pub ledger: Ledger,
}

/// 共有画面ではパスに`token`も含まれるため、`Path<i64>`ではなくこれで`id`を受け取る。
#[derive(Deserialize)]
pub struct IdPath {
    pub id: i64,
}

impl Viewer {
    pub fn is_shared(&self) -> bool {
        self.shared.is_some()
    }

    /// 普段の画面で開ける台帳は、必ず編集もできる（`enter`を参照）。
    pub fn can_edit(&self) -> bool {
        self.shared.is_none()
    }

    pub fn logged_in(&self) -> bool {
        self.user.is_some()
    }

    /// 未ログインなら0（どのユーザーとも一致しない）。
    pub fn user_id(&self) -> i64 {
        self.user.as_ref().map_or(0, |u| u.id)
    }

    /// 共有画面のときだけ、持ち主の表示名。
    pub fn owner_name(&self) -> Option<&str> {
        self.shared.as_ref().map(|s| s.owner_name.as_str())
    }

    /// リンクの先頭に付けるパス。普段の画面では空。
    pub fn base(&self) -> String {
        self.shared
            .as_ref()
            .map_or(String::new(), |s| format!("/u/{}", s.token))
    }

    /// 一覧画面へのURL。共有画面では、見ている台帳も引き継ぐ。
    pub fn url(&self, path: &str) -> String {
        match self.shared {
            Some(_) => format!("{}{path}?ledger_id={}", self.base(), self.ledger.id),
            None => path.to_string(),
        }
    }

    /// 条件を1つ指定した一覧画面へのURL。
    pub fn filter_url(&self, path: &str, key: &str, value: impl std::fmt::Display) -> String {
        let url = self.url(path);
        let separator = if url.contains('?') { '&' } else { '?' };
        format!(
            "{url}{separator}{key}={}",
            urlencoding::encode(&value.to_string())
        )
    }

    /// 指定した台帳の中身を開く。見る権限がなければ`false`。
    pub async fn enter(&mut self, state: &AppState, ledger_id: i64) -> Result<bool, sqlx::Error> {
        let found = match &self.shared {
            Some(shared) => {
                sqlx::query_as(
                    "SELECT id, owner_user_id FROM ledgers WHERE id = ? AND owner_user_id = ?",
                )
                .bind(ledger_id)
                .bind(shared.owner_id)
                .fetch_optional(&state.db)
                .await?
            }
            None => ledger::find_editable(state, self.user_id(), ledger_id).await?,
        };
        let allowed = found.is_some();
        if let Some(ledger) = found {
            self.ledger = ledger;
        }
        Ok(allowed)
    }

    /// `sql`（IDから`ledger_id`を引くSELECT）で見つけた台帳を開く。
    pub async fn enter_item(
        &mut self,
        state: &AppState,
        sql: &'static str,
        id: i64,
    ) -> Result<bool, sqlx::Error> {
        let row: Option<(Option<i64>,)> = sqlx::query_as(sql)
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
        match row {
            Some((Some(ledger_id),)) => self.enter(state, ledger_id).await,
            _ => Ok(false),
        }
    }

    pub async fn ledgers(&self, state: &AppState) -> Result<Vec<LedgerOption>, sqlx::Error> {
        let (user_id, with_joined) = match &self.shared {
            Some(shared) => (shared.owner_id, false),
            None => (self.user_id(), true),
        };
        ledger::ledger_options(state, user_id, self.ledger.id, with_joined).await
    }
}

async fn load(parts: &mut Parts, state: &AppState) -> Result<Viewer, Response> {
    let token = match RawPathParams::from_request_parts(parts, state).await {
        Ok(params) => params
            .iter()
            .find(|(key, _)| *key == "token")
            .map(|(_, value)| value.to_string()),
        Err(_) => None,
    };
    let user = <CurrentUser as FromRequestParts<AppState>>::from_request_parts(parts, state).await;
    let db_error = |e: sqlx::Error| AppError::from(e).into_response();

    let Some(token) = token else {
        let user = user.map_err(IntoResponse::into_response)?;
        let session = Session::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let ledger = ledger::active_ledger(&session, state, user.id)
            .await
            .map_err(db_error)?;
        return Ok(Viewer {
            user: Some(user),
            shared: None,
            ledger,
        });
    };

    // 毎回DBの現在のトークンと照合するため、再発行・停止すると即座に見られなくなる。
    let owner: Option<(i64, String)> =
        sqlx::query_as("SELECT id, display_name FROM users WHERE share_token = ?")
            .bind(&token)
            .fetch_optional(&state.db)
            .await
            .map_err(db_error)?;
    let Some((owner_id, owner_name)) = owner else {
        return Err(not_found(
            "この共有URLは無効です。発行した人に新しいURLを確認してください。",
        ));
    };
    let requested = parts
        .uri
        .query()
        .unwrap_or_default()
        .split('&')
        .find_map(|pair| pair.strip_prefix("ledger_id="))
        .and_then(|id| id.parse().ok());
    let ledger = ledger::find_owned_or_first(state, owner_id, requested)
        .await
        .map_err(db_error)?;
    Ok(Viewer {
        user: user.ok(),
        shared: Some(Shared {
            token,
            owner_id,
            owner_name,
        }),
        ledger,
    })
}

impl FromRequestParts<AppState> for Viewer {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        load(parts, state).await
    }
}

/// 見る権限がないもの・存在しないものを開いたときの戻り先。
pub fn back_to(viewer: &Viewer, path: &str) -> Response {
    Redirect::to(&viewer.url(path)).into_response()
}
