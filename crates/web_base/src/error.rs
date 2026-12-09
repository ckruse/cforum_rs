/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use askama_web::WebTemplate;
use axum::Json;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use cf_core::CoreError;
use serde_json::json;

use crate::middlewares::context::Ctx;

#[cfg(test)]
mod tests;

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
    #[error("too many requests")]
    TooManyRequests(Duration),
    #[error("Das Forum ist zurzeit gesperrt. Bitte versuche es später noch einmal.")]
    Locked,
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

impl WebError {
    fn status(&self) -> StatusCode {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Forbidden | Self::Core(CoreError::Forbidden) | Self::Core(CoreError::AuthenticationFailed) => {
                StatusCode::FORBIDDEN
            }
            Self::TooManyRequests(_) => StatusCode::TOO_MANY_REQUESTS,
            Self::Locked => StatusCode::SERVICE_UNAVAILABLE,
            Self::Internal(_)
            | Self::Core(CoreError::Config(_))
            | Self::Core(CoreError::Sqlx(_))
            | Self::Core(CoreError::General(_))
            | Self::Core(CoreError::JobError(_))
            | Self::Core(CoreError::QueryBuilder(_)) => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Core(CoreError::Validation(_)) => StatusCode::UNPROCESSABLE_ENTITY,
        }
    }

    fn title(&self) -> String {
        match self {
            Self::NotFound => "Seite konnte nicht gefunden werden",
            Self::Forbidden | Self::Core(CoreError::Forbidden) => "Zugriff verboten",
            Self::Internal(_) => "Allgemeiner Fehler",
            Self::TooManyRequests(_) => "Zu viele Anfragen",
            Self::Locked => "Das Forum ist gesperrt",
            Self::Core(CoreError::AuthenticationFailed) => "Autentifizierung ist fehlgeschlagen",
            Self::Core(CoreError::Config(_)) => "Konfigurationsfehler",
            Self::Core(CoreError::Sqlx(_)) => "Datenbank-Fehler",
            Self::Core(CoreError::General(_)) => "Allgemeiner Fehler",
            Self::Core(CoreError::Validation(_)) => "Validierungsfehler",
            Self::Core(CoreError::JobError(_)) => "Fehler beim Erzeugen eines Hintergrund-Jobs",
            Self::Core(CoreError::QueryBuilder(_)) => "Datenbank-Fehler",
        }
        .to_owned()
    }

    fn description(&self) -> String {
        match self {
            Self::Locked => return self.to_string(),
            Self::NotFound => "Die angeforderte Seite existiert nicht oder nicht mehr.",
            Self::Forbidden | Self::Core(CoreError::Forbidden) => "Du hast keine Berechtigung, diese Seite aufzurufen.",
            Self::Core(CoreError::AuthenticationFailed) => "Die Anmeldung ist fehlgeschlagen.",
            Self::TooManyRequests(_) => {
                "Du hast in kurzer Zeit zu viele Anfragen gestellt. Bitte warte einen Moment und versuche es dann \
                 erneut."
            }
            Self::Core(CoreError::Validation(_)) => "Die übermittelten Daten sind ungültig.",
            Self::Internal(_)
            | Self::Core(CoreError::Config(_))
            | Self::Core(CoreError::Sqlx(_))
            | Self::Core(CoreError::General(_))
            | Self::Core(CoreError::JobError(_))
            | Self::Core(CoreError::QueryBuilder(_)) => {
                "Bei der Verarbeitung deiner Anfrage ist ein Fehler aufgetreten. Bitte versuche es später noch einmal."
            }
        }
        .to_owned()
    }

    fn error_kind(&self) -> Option<&'static str> {
        match self {
            Self::Internal(_) => Some("WebError::Internal"),
            Self::Core(CoreError::Config(_)) => Some("CoreError::Config"),
            Self::Core(CoreError::Sqlx(_)) => Some("CoreError::Sqlx"),
            Self::Core(CoreError::General(_)) => Some("CoreError::General"),
            Self::Core(CoreError::JobError(_)) => Some("CoreError::JobError"),
            Self::Core(CoreError::QueryBuilder(_)) => Some("CoreError::QueryBuilder"),

            Self::NotFound
            | Self::Forbidden
            | Self::TooManyRequests(_)
            | Self::Locked
            | Self::Core(CoreError::Forbidden | CoreError::AuthenticationFailed | CoreError::Validation(_)) => None,
        }
    }

    fn report(&self) {
        let Some(kind) = self.error_kind() else {
            return;
        };

        let message = match self {
            Self::Internal(message) => message.clone(),
            _ => self.to_string(),
        };

        tracing::error!(error.kind = kind, "{message}");
        cf_telemetry::record_error(kind, &message);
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
        self.report();

        let status = self.status();
        let title = self.title();

        let mut response = if let WebError::TooManyRequests(duration) = self
            && let Ok(duration) = header::HeaderValue::from_str(&retry_after(duration).to_string())
        {
            (status, [(header::RETRY_AFTER, duration)], title).into_response()
        } else {
            (status, title).into_response()
        };

        response.extensions_mut().insert(Arc::new(self));
        response
    }
}

impl WebError {
    pub fn response(&self, ctx: Ctx) -> Response {
        let status = self.status();
        let title = self.title();

        let tpl = ErrorTemplate {
            ctx,
            title,
            description: self.description(),
        };

        if let WebError::TooManyRequests(duration) = self
            && let Ok(duration) = header::HeaderValue::from_str(&retry_after(*duration).to_string())
        {
            (status, [(header::RETRY_AFTER, duration)], tpl).into_response()
        } else {
            (status, tpl).into_response()
        }
    }
}

#[derive(Debug)]
pub struct ApiError(WebError);

impl<E: Into<WebError>> From<E> for ApiError {
    fn from(value: E) -> Self {
        Self(value.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        self.0.report();

        let status = self.0.status();
        let body = Json(json!({ "error": self.0.title() }));
        let cache_control = (header::CACHE_CONTROL, header::HeaderValue::from_static("private, no-cache"));

        if let WebError::TooManyRequests(duration) = self.0
            && let Ok(duration) = header::HeaderValue::from_str(&retry_after(duration).to_string())
        {
            (status, [cache_control, (header::RETRY_AFTER, duration)], body).into_response()
        } else {
            (status, [cache_control], body).into_response()
        }
    }
}

pub fn retry_after(retry_after: Duration) -> u128 {
    retry_after.as_millis().div_ceil(1000)
}
