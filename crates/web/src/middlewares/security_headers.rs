use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

pub async fn set_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;

    response
        .headers_mut()
        // needed for CSRF; do not change to `no-referrer`!
        .insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));

    response
}
