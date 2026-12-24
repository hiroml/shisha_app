use super::auth::{
    after_login, allow_registration, start_session, LoginTemplate, REGISTER_BLOCKED,
};
use crate::auth::CurrentUser;
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::{Deserialize, Serialize};
use tower_sessions::Session;

const SESSION_FLOW_KEY: &str = "google_flow";
const SESSION_PENDING_KEY: &str = "google_pending";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/google", get(login))
        .route("/auth/google/callback", get(callback))
        .route("/auth/google/register", get(register_form).post(register))
        .route("/profile/google/link", post(link))
        .route("/profile/google/unlink", post(unlink))
}

/// Googleへ移動してから戻ってくるまでの間、セッションに保存する情報。
#[derive(Serialize, Deserialize)]
struct Flow {
    state: String,
    verifier: String,
    /// プロフィール画面からの連携なら、連携先のユーザー。ログインなら`None`。
    link_user_id: Option<i64>,
}

/// Googleの確認は済んだが、まだアカウントがない人。
#[derive(Serialize, Deserialize)]
struct Pending {
    sub: String,
    name: String,
}

fn login_error(message: &str) -> Response {
    LoginTemplate {
        error: Some(message.to_string()),
        google_enabled: true,
    }
    .into_response()
}

async fn begin(state: &AppState, session: &Session, link_user_id: Option<i64>) -> Redirect {
    let Some(google) = &state.google else {
        return Redirect::to("/login");
    };
    let random = || uuid::Uuid::new_v4().simple().to_string();
    let flow = Flow {
        state: random(),
        verifier: random() + &random(),
        link_user_id,
    };
    let url = google.authorize_url(&flow.state, &flow.verifier);
    match session.insert(SESSION_FLOW_KEY, flow).await {
        Ok(()) => Redirect::to(&url),
        Err(_) => Redirect::to("/login"),
    }
}

async fn login(State(state): State<AppState>, session: Session) -> Redirect {
    begin(&state, &session, None).await
}

async fn link(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
) -> Redirect {
    begin(&state, &session, Some(current_user.id)).await
}

/// 連携を解除する。パスワードがない人は二度とログインできなくなるので解除できない。
async fn unlink(current_user: CurrentUser, State(state): State<AppState>) -> Redirect {
    let result =
        sqlx::query("UPDATE users SET google_sub = NULL WHERE id = ? AND password_hash <> ''")
            .bind(current_user.id)
            .execute(&state.db)
            .await;
    if let Err(e) = result {
        tracing::warn!("google unlink failed: {e}");
    }
    Redirect::to("/profile/edit")
}

#[derive(Deserialize)]
struct CallbackQuery {
    #[serde(default)]
    code: String,
    #[serde(default)]
    state: String,
}

async fn callback(
    current_user: Option<CurrentUser>,
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<CallbackQuery>,
) -> Response {
    let Some(google) = &state.google else {
        return Redirect::to("/login").into_response();
    };
    // 1回限り。取り出した時点で消すので、同じURLを開き直しても使えない。
    let flow: Option<Flow> = session.remove(SESSION_FLOW_KEY).await.ok().flatten();
    let Some(flow) = flow.filter(|f| f.state == query.state && !query.code.is_empty()) else {
        return login_error("Googleでのログインを完了できませんでした。もう一度お試しください。");
    };
    let user = match google.fetch_user(query.code, flow.verifier).await {
        Ok(user) if !user.sub.is_empty() => user,
        Ok(_) => return login_error("Googleのアカウント情報を取得できませんでした。"),
        Err(e) => {
            tracing::warn!("google login failed: {e}");
            return login_error("Googleとの通信に失敗しました。時間をおいてお試しください。");
        }
    };

    if let Some(user_id) = flow.link_user_id {
        // 途中で別のユーザーに切り替わっていたら連携しない。
        if current_user.map(|u| u.id) != Some(user_id) {
            return login_error("ログイン状態が変わったため、連携を中止しました。");
        }
        let result = sqlx::query("UPDATE users SET google_sub = ? WHERE id = ?")
            .bind(&user.sub)
            .bind(user_id)
            .execute(&state.db)
            .await;
        return match result {
            Ok(_) => Redirect::to("/profile/edit").into_response(),
            // 一意制約に違反した場合。
            Err(_) => Redirect::to("/profile/edit?google=in_use").into_response(),
        };
    }

    let existing = sqlx::query_as::<_, (i64,)>("SELECT id FROM users WHERE google_sub = ?")
        .bind(&user.sub)
        .fetch_optional(&state.db)
        .await;
    match existing {
        Ok(Some((user_id,))) => {
            if start_session(&session, user_id).await {
                after_login(&session).await.into_response()
            } else {
                login_error("内部エラーが発生しました。")
            }
        }
        Ok(None) => {
            let pending = Pending {
                sub: user.sub,
                name: user.name,
            };
            match session.insert(SESSION_PENDING_KEY, pending).await {
                Ok(()) => Redirect::to("/auth/google/register").into_response(),
                Err(_) => login_error("内部エラーが発生しました。"),
            }
        }
        Err(e) => {
            tracing::warn!("google user lookup failed: {e}");
            login_error("内部エラーが発生しました。")
        }
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "google_register.html")]
struct GoogleRegisterTemplate {
    error: Option<String>,
    display_name: String,
}

async fn pending(session: &Session) -> Option<Pending> {
    session.get(SESSION_PENDING_KEY).await.ok().flatten()
}

async fn register_form(session: Session) -> Response {
    match pending(&session).await {
        Some(pending) => GoogleRegisterTemplate {
            error: None,
            display_name: pending.name,
        }
        .into_response(),
        None => Redirect::to("/login").into_response(),
    }
}

#[derive(Deserialize)]
struct RegisterForm {
    display_name: String,
}

async fn register(
    State(state): State<AppState>,
    session: Session,
    headers: axum::http::HeaderMap,
    Form(form): Form<RegisterForm>,
) -> Response {
    let Some(pending) = pending(&session).await else {
        return Redirect::to("/login").into_response();
    };
    let display_name = form.display_name.trim();
    if display_name.is_empty() {
        return GoogleRegisterTemplate {
            error: Some("表示名を入力してください。".to_string()),
            display_name: String::new(),
        }
        .into_response();
    }
    if !allow_registration(&state, &headers) {
        return login_error(REGISTER_BLOCKED);
    }
    // ユーザー名はパスワードログイン専用なので、重複しない値を自動で入れておく。
    let result = sqlx::query(
        "INSERT INTO users (username, password_hash, display_name, google_sub) VALUES (?, '', ?, ?)",
    )
    .bind(format!("google-{}", uuid::Uuid::new_v4().simple()))
    .bind(display_name)
    .bind(&pending.sub)
    .execute(&state.db)
    .await;
    let user_id = match result {
        Ok(res) => res.last_insert_rowid(),
        Err(e) => {
            tracing::warn!("google registration failed: {e}");
            return login_error("登録できませんでした。もう一度Googleでログインしてください。");
        }
    };
    let _ = session.remove::<Pending>(SESSION_PENDING_KEY).await;
    let prepared = async {
        crate::db::bootstrap_admin(&state.db).await?;
        crate::ledger::ensure_default_ledger(&state, user_id).await
    };
    if let Err(e) = prepared.await {
        return crate::error::AppError::from(e).into_response();
    }
    if start_session(&session, user_id).await {
        after_login(&session).await.into_response()
    } else {
        login_error("内部エラーが発生しました。")
    }
}
