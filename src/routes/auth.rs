use crate::auth::{hash_password, verify_password, CurrentUser, SESSION_USER_ID_KEY};
use crate::login_limit::{client_id, WINDOW_MINUTES};
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::response::Redirect;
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
}

#[derive(Template, WebTemplate)]
#[template(path = "login.html")]
struct LoginTemplate {
    error: Option<String>,
}

async fn register_form() -> impl IntoResponse {
    RegisterTemplate { error: None }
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
    Form(form): Form<RegisterForm>,
) -> impl IntoResponse {
    let username = form.username.trim();
    let display_name = form.display_name.trim();

    if username.is_empty() || display_name.is_empty() {
        return RegisterTemplate {
            error: Some("ユーザー名と表示名は必須です。".to_string()),
        }
        .into_response();
    }
    if form.password.len() < 8 {
        return RegisterTemplate {
            error: Some("パスワードは8文字以上にしてください。".to_string()),
        }
        .into_response();
    }
    if form.password != form.password_confirm {
        return RegisterTemplate {
            error: Some("パスワードが一致しません。".to_string()),
        }
        .into_response();
    }

    let password_hash = match hash_password(&form.password) {
        Ok(hash) => hash,
        Err(_) => {
            return RegisterTemplate {
                error: Some("内部エラーが発生しました。".to_string()),
            }
            .into_response();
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
        Err(_) => {
            return RegisterTemplate {
                error: Some("そのユーザー名は既に使われています。".to_string()),
            }
            .into_response();
        }
    };

    let _ = crate::db::bootstrap_admin(&state.db).await;
    crate::ledger::ensure_default_ledger(&state, user_id).await;

    if session.insert(SESSION_USER_ID_KEY, user_id).await.is_err() {
        return RegisterTemplate {
            error: Some("内部エラーが発生しました。".to_string()),
        }
        .into_response();
    }

    Redirect::to("/").into_response()
}

async fn login_form() -> impl IntoResponse {
    LoginTemplate { error: None }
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
) -> impl IntoResponse {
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
        };
        return (StatusCode::TOO_MANY_REQUESTS, template).into_response();
    };

    let row = sqlx::query_as::<_, (i64, String)>(
        "SELECT id, password_hash FROM users WHERE username = ?",
    )
    .bind(username)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some((user_id, password_hash)) = row else {
        return LoginTemplate {
            error: Some("ユーザー名またはパスワードが違います。".to_string()),
        }
        .into_response();
    };

    if !verify_password(&form.password, &password_hash) {
        return LoginTemplate {
            error: Some("ユーザー名またはパスワードが違います。".to_string()),
        }
        .into_response();
    }

    state.login_limiter.succeed(attempt);

    if session.cycle_id().await.is_err()
        || session.insert(SESSION_USER_ID_KEY, user_id).await.is_err()
    {
        return LoginTemplate {
            error: Some("内部エラーが発生しました。".to_string()),
        }
        .into_response();
    }

    Redirect::to("/").into_response()
}

async fn logout(_current_user: CurrentUser, session: Session) -> impl IntoResponse {
    let _ = session.flush().await;
    Redirect::to("/login")
}
