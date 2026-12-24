use askama::Template;
use askama_web::WebTemplate;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

#[derive(Template, WebTemplate)]
#[template(path = "error.html")]
struct ErrorTemplate {
    title: &'static str,
    message: &'static str,
}

/// 想定外のDBエラー。保存できていないのに成功したように見せないため、必ずエラー画面を出す。
pub struct AppError(sqlx::Error);

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        Self(e)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        tracing::error!("database error: {}", self.0);
        let page = ErrorTemplate {
            title: "処理を完了できませんでした",
            message:
                "変更は保存されていません。少し待ってから、前の画面に戻ってもう一度お試しください。",
        };
        (StatusCode::INTERNAL_SERVER_ERROR, page).into_response()
    }
}

pub fn not_found(message: &'static str) -> Response {
    let page = ErrorTemplate {
        title: "ページを開けません",
        message,
    };
    (StatusCode::NOT_FOUND, page).into_response()
}

pub fn is_unique_violation(e: &sqlx::Error) -> bool {
    e.as_database_error()
        .is_some_and(|e| e.is_unique_violation())
}
