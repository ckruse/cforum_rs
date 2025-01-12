use axum::extract::rejection::PathRejection;
use axum::extract::{FromRequestParts, Path};
use axum::http::request::Parts;
use serde::Deserialize;

use crate::error::WebError;

#[derive(Deserialize)]
struct ThreadSlugParams {
    year: String,
    month: String,
    day: String,
    slug: String,
}

pub struct ThreadSlug(pub String);

impl<S: Send + Sync> FromRequestParts<S> for ThreadSlug {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Path(ThreadSlugParams { year, month, day, slug }) =
            Path::from_request_parts(parts, state).await.map_err(|e| match e {
                PathRejection::FailedToDeserializePathParams(_) => WebError::NotFound,
                other => WebError::Internal(other.body_text()),
            })?;

        Ok(ThreadSlug(format!("/{year}/{month}/{day}/{slug}")))
    }
}

#[derive(Deserialize)]
struct MessageIdParams {
    mid: String,
}

pub struct MessageId(pub i64);

impl<S: Send + Sync> FromRequestParts<S> for MessageId {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Path(MessageIdParams { mid }) = Path::from_request_parts(parts, state).await.map_err(|e| match e {
            PathRejection::FailedToDeserializePathParams(_) => WebError::NotFound,
            other => WebError::Internal(other.body_text()),
        })?;

        if mid.is_empty() || !mid.bytes().all(|b| b.is_ascii_digit()) {
            return Err(WebError::NotFound);
        }

        mid.parse().map(MessageId).map_err(|_| WebError::NotFound)
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use pretty_assertions::assert_eq;
    use tower::ServiceExt;

    use super::*;

    async fn echo_slug(ThreadSlug(slug): ThreadSlug) -> String {
        slug
    }

    fn router() -> Router {
        Router::new().route("/all/{year}/{month}/{day}/{slug}/mark-read", get(echo_slug))
    }

    async fn call(uri: &str) -> (StatusCode, String) {
        let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
        let response = router().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();

        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn builds_slug_from_path_params() {
        let (status, body) = call("/all/2023/nov/15/some-thread/mark-read").await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "/2023/nov/15/some-thread");
    }

    #[tokio::test]
    async fn keeps_params_verbatim() {
        let (status, body) = call("/all/2023/nov/05/some-thread/mark-read").await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "/2023/nov/05/some-thread");
    }

    #[tokio::test]
    async fn invalid_params_are_not_found() {
        let (status, _) = call("/all/2023/nov/15/%FF/mark-read").await;

        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    async fn echo_mid(MessageId(mid): MessageId) -> String {
        mid.to_string()
    }

    async fn call_mid(uri: &str) -> StatusCode {
        let router = Router::new().route("/all/{year}/{month}/{day}/{slug}/{mid}", get(echo_mid));
        let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
        router.oneshot(request).await.unwrap().status()
    }

    #[tokio::test]
    async fn parses_message_id() {
        assert_eq!(call_mid("/all/2023/nov/15/some-thread/42").await, StatusCode::OK);
    }

    #[tokio::test]
    async fn non_numeric_message_id_is_not_found() {
        assert_eq!(call_mid("/all/2023/nov/15/some-thread/abc").await, StatusCode::NOT_FOUND);
        assert_eq!(call_mid("/all/2023/nov/15/some-thread/+42").await, StatusCode::NOT_FOUND);
        assert_eq!(call_mid("/all/2023/nov/15/some-thread/99999999999999999999").await, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn outside_of_routing_is_internal_error() {
        let (mut parts, _) = Request::new(()).into_parts();
        let result = ThreadSlug::from_request_parts(&mut parts, &()).await;

        assert!(matches!(result, Err(WebError::Internal(_))));
    }
}
