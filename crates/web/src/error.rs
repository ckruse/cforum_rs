use askama::Template;
use askama_web::WebTemplate;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use cf_core::CoreError;

use crate::middlewares::context::Ctx;

#[derive(thiserror::Error, Debug)]
pub enum WebError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),
    #[error("not found")]
    NotFound,
    #[error("forbidden")]
    Forbidden,
    #[error("internal server error")]
    Internal(String),
}

impl From<tower_sessions::session::Error> for WebError {
    fn from(value: tower_sessions::session::Error) -> Self {
        Self::Internal(value.to_string())
    }
}

impl From<sqlx::Error> for WebError {
    fn from(value: sqlx::Error) -> Self {
        Self::Internal(value.to_string())
    }
}

impl From<cf_jobs::JobError> for WebError {
    fn from(value: cf_jobs::JobError) -> Self {
        Self::Internal(value.to_string())
    }
}

impl WebError {
    fn status(&self) -> StatusCode {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Forbidden | Self::Core(CoreError::AuthenticationFailed) => StatusCode::FORBIDDEN,
            Self::Internal(_)
            | Self::Core(CoreError::Config(_))
            | Self::Core(CoreError::Sqlx(_))
            | Self::Core(CoreError::General(_))
            | Self::Core(CoreError::JobError(_)) => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Core(CoreError::Validation(_)) => StatusCode::UNPROCESSABLE_ENTITY,
        }
    }

    fn title(&self) -> String {
        match self {
            Self::NotFound => "Seite konnte nicht gefunden werden",
            Self::Forbidden => "Zugriff verboten",
            Self::Internal(_) => "Allgemeiner Fehler",
            Self::Core(CoreError::AuthenticationFailed) => "Autentifizierung ist fehlgeschlagen",
            Self::Core(CoreError::Config(_)) => "Konfigurationsfehler",
            Self::Core(CoreError::Sqlx(_)) => "Datenbank-Fehler",
            Self::Core(CoreError::General(_)) => "Allgemeiner Fehler",
            Self::Core(CoreError::Validation(_)) => "Validierungsfehler",
            Self::Core(CoreError::JobError(_)) => "Fehler beim Erzeugen eines Hintergrund-Jobs",
        }
        .to_owned()
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "error.html.j2")]
struct ErrorTemplate {
    ctx: Ctx,
    title: String,
    description: String,
}

impl IntoResponse for WebError {
    fn into_response(self) -> Response {
        let status = self.status();
        let title = self.title();

        (status, title).into_response()
    }
}

impl WebError {
    pub fn response(self, ctx: Ctx) -> Response {
        let status = self.status();
        let title = self.title();

        (
            status,
            ErrorTemplate {
                ctx,
                title,
                description: self.to_string(),
            },
        )
            .into_response()
    }
}
