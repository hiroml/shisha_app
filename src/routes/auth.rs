use crate::auth::{
    hash_password, verify_password, CurrentUser, SESSION_AFTER_LOGIN_KEY, SESSION_USER_ID_KEY,
};
use crate::error::{is_unique_violation, AppError};
use crate::login_limit::{client_id, WINDOW_MINUTES};
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use tower_sessions::Session;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/register", get(register_form).post(register_submit))
        .route("/login", get(login_form).post(login_submit))
        .route("/logout", post(logout))
}

#[derive(Template, WebTemplate)]
#[template(path = "register.html")]
struct RegisterTemplate {
    error: Option<String>,
    google_enabled: bool,
}

#[derive(Template, WebTemplate)]
#[template(path = "login.html")]
pub(super) struct LoginTemplate {
    pub(super) error: Option<String>,
    pub(super) google_enabled: bool,
}

async fn register_form(State(state): State<AppState>) -> impl IntoResponse {
    RegisterTemplate {
        error: None,
        google_enabled: state.google.is_some(),
    }
}

#[derive(Deserialize)]
struct RegisterForm {
    username: String,
    display_name: String,
    password: String,
    password_confirm: String,
}

async fn register_submit(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Form(form): Form<RegisterForm>,
) -> Result<Response, AppError> {
    let username = form.username.trim();
    let display_name = form.display_name.trim();

    if username.is_empty() || display_name.is_empty() {
        return Ok(RegisterTemplate {
            error: Some("ユーザー名と表示名は必須です。".to_string()),
            google_enabled: state.google.is_some(),
        }
        .into_response());
    }
    if form.password.len() < 8 {
        return Ok(RegisterTemplate {
            error: Some("パスワードは8文字以上にしてください。".to_string()),
            google_enabled: state.google.is_some(),
        }
        .into_response());
    }
    if form.password != form.password_confirm {
        return Ok(RegisterTemplate {
            error: Some("パスワードが一致しません。".to_string()),
            google_enabled: state.google.is_some(),
        }
        .into_response());
    }

    if !allow_registration(&state, &headers) {
        let template = RegisterTemplate {
            error: Some(REGISTER_BLOCKED.to_string()),
            google_enabled: state.google.is_some(),
        };
        return Ok((StatusCode::TOO_MANY_REQUESTS, template).into_response());
    }

    let password_hash = match hash_password(&form.password) {
        Ok(hash) => hash,
        Err(_) => {
            return Ok(RegisterTemplate {
                error: Some("内部エラーが発生しました。".to_string()),
                google_enabled: state.google.is_some(),
            }
            .into_response());
        }
    };

    let result =
        sqlx::query("INSERT INTO users (username, password_hash, display_name) VALUES (?, ?, ?)")
            .bind(username)
            .bind(&password_hash)
            .bind(display_name)
            .execute(&state.db)
            .await;

    let user_id = match result {
        Ok(res) => res.last_insert_rowid(),
        Err(e) if is_unique_violation(&e) => {
            return Ok(RegisterTemplate {
                error: Some("そのユーザー名は既に使われています。".to_string()),
                google_enabled: state.google.is_some(),
            }
            .into_response());
        }
        Err(e) => return Err(e.into()),
    };

    crate::db::bootstrap_admin(&state.db).await?;
    crate::ledger::ensure_default_ledger(&state, user_id).await?;

    if !start_session(&session, user_id).await {
        return Ok(RegisterTemplate {
            error: Some("内部エラーが発生しました。".to_string()),
            google_enabled: state.google.is_some(),
        }
        .into_response());
    }

    Ok(after_login(&session).await.into_response())
}

/// ログイン状態にする。セッション固定攻撃を防ぐため、必ずIDを作り直す。
pub(super) async fn start_session(session: &Session, user_id: i64) -> bool {
    session.cycle_id().await.is_ok() && session.insert(SESSION_USER_ID_KEY, user_id).await.is_ok()
}

/// ログインや新規登録の直後に開く画面。招待URLから来た人は、その続きに戻す。
pub(super) async fn after_login(session: &Session) -> Redirect {
    let next: Option<String> = session.remove(SESSION_AFTER_LOGIN_KEY).await.ok().flatten();
    Redirect::to(next.as_deref().unwrap_or("/"))
}

pub(super) const REGISTER_BLOCKED: &str =
    "新規登録が続いたため、一時的に停止しています。15分ほど待ってからもう一度お試しください。";

/// 同じ接続元からの新規登録を、15分に5回までに制限する。
pub(super) fn allow_registration(state: &AppState, headers: &HeaderMap) -> bool {
    state
        .register_limiter
        .begin(&client_id(headers), "", std::time::Instant::now())
        .is_some()
}

async fn login_form(State(state): State<AppState>) -> impl IntoResponse {
    LoginTemplate {
        error: None,
        google_enabled: state.google.is_some(),
    }
}

#[derive(Deserialize)]
struct LoginForm {
    username: String,
    password: String,
}

async fn login_submit(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Form(form): Form<LoginForm>,
) -> Result<Response, AppError> {
    let username = form.username.trim();
    let Some(attempt) =
        state
            .login_limiter
            .begin(&client_id(&headers), username, std::time::Instant::now())
    else {
        let template = LoginTemplate {
            error: Some(format!(
                "ログインの失敗が続いたため、一時的に停止しています。{WINDOW_MINUTES}分ほど待ってからもう一度お試しください。"
            )),
            google_enabled: state.google.is_some(),
        };
        return Ok((StatusCode::TOO_MANY_REQUESTS, template).into_response());
    };

    let row = sqlx::query_as::<_, (i64, String)>(
        "SELECT id, password_hash FROM users WHERE username = ?",
    )
    .bind(username)
    .fetch_optional(&state.db)
    .await?;

    let Some((user_id, password_hash)) = row else {
        return Ok(LoginTemplate {
            error: Some("ユーザー名またはパスワードが違います。".to_string()),
            google_enabled: state.google.is_some(),
        }
        .into_response());
    };

    if !verify_password(&form.password, &password_hash) {
        return Ok(LoginTemplate {
            error: Some("ユーザー名またはパスワードが違います。".to_string()),
            google_enabled: state.google.is_some(),
        }
        .into_response());
    }

    state.login_limiter.succeed(attempt);

    if !start_session(&session, user_id).await {
        return Ok(LoginTemplate {
            error: Some("内部エラーが発生しました。".to_string()),
            google_enabled: state.google.is_some(),
        }
        .into_response());
    }

    Ok(after_login(&session).await.into_response())
}

async fn logout(_current_user: CurrentUser, session: Session) -> impl IntoResponse {
    let _ = session.flush().await;
    Redirect::to("/login")
}
