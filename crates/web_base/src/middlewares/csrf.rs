use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use cf_domains::AppState;
use cf_domains::forums::Forum;

use crate::error::WebError;
use crate::middlewares::url_rewrite::HostForum;

#[cfg(test)]
mod tests;

pub fn expected_origin(state: &AppState, host_forum: Option<&Forum>) -> Option<String> {
    match host_forum.and_then(|forum| forum.host.as_deref()) {
        Some(host) => Some(state.config.origin_for_host(host)),
        None => state.config.origin().map(str::to_owned),
    }
}

pub fn same_origin(headers: &HeaderMap, expected: Option<&str>) -> bool {
    if let Some(site) = headers.get("sec-fetch-site") {
        return matches!(site.as_bytes(), b"same-origin" | b"none");
    }

    match headers.get(header::ORIGIN) {
        Some(origin) => expected.is_some_and(|expected| origin.as_bytes().eq_ignore_ascii_case(expected.as_bytes())),
        None => true,
    }
}

pub async fn protect(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if matches!(*request.method(), Method::GET | Method::HEAD | Method::OPTIONS)
        || same_origin(
            request.headers(),
            expected_origin(
                &state,
                request
                    .extensions()
                    .get::<HostForum>()
                    .map(|HostForum(forum)| forum.as_ref()),
            )
            .as_deref(),
        )
    {
        return next.run(request).await;
    }

    let headers = request.headers();

    tracing::info!(
        path = request.uri().path(),
        sec_fetch_site = ?headers.get("sec-fetch-site"),
        origin = ?headers.get(header::ORIGIN),
        "cross-origin request rejected"
    );

    WebError::Forbidden.into_response()
}
