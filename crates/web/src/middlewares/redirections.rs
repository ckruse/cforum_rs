use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use cf_domains::{AppState, redirections};

use crate::helpers;

pub async fn redirect(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let lookup = matches!(*request.method(), Method::GET | Method::HEAD);
    let path = request.uri().path().to_owned();

    let response = next.run(request).await;

    if !lookup || response.status() != StatusCode::NOT_FOUND {
        return response;
    }

    match redirections::find(&path, &state.pool).await {
        Ok(Some(redirection)) => {
            let status = u16::try_from(redirection.http_status)
                .ok()
                .and_then(|status| StatusCode::from_u16(status).ok())
                .filter(StatusCode::is_redirection)
                .unwrap_or(StatusCode::MOVED_PERMANENTLY);

            helpers::redirect(status, &redirection.destination)
        }

        Ok(None) => response,

        Err(e) => {
            tracing::warn!(error = ?e, path, "could not look up redirection");
            response
        }
    }
}
