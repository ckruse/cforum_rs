use std::sync::Arc;

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use cf_domains::rate_limit::{RateLimiter, ip_key};

use crate::error::WebError;
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::Ctx;

pub async fn by_ip(
    State(limiter): State<Arc<RateLimiter>>,
    ClientIp(ip): ClientIp,
    request: Request,
    next: Next,
) -> Response {
    match limiter.hit(&ip_key(ip)).await {
        Ok(()) => next.run(request).await,
        Err(retry_after) => {
            tracing::info!(%ip, path = request.uri().path(), "rate limit exceeded");

            let Some(ctx) = request.extensions().get::<Ctx>().cloned() else {
                return WebError::TooManyRequests(retry_after).into_response();
            };

            WebError::TooManyRequests(retry_after).response(ctx)
        }
    }
}
