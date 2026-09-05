use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;
use cf_domains::AppState;

use crate::csp::{self, OwnAssets};

pub async fn set_headers(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;

    let policy = csp::policy(&state, response.extensions().get::<OwnAssets>());
    let headers = response.headers_mut();

    // needed for CSRF; do not change to `no-referrer`!
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));

    match HeaderValue::from_str(&policy) {
        Ok(value) => {
            headers.insert(header::CONTENT_SECURITY_POLICY, value);
        }

        Err(e) => tracing::error!(error = ?e, policy, "invalid content security policy"),
    }

    response
}
