use axum::http::HeaderValue;
use cf_domains::forums::ForumType;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::*;

const ORIGIN: &str = "http://localhost:4001";

#[test]
fn same_origin_decides_by_fetch_metadata_then_origin() {
    let cases = [
        (Some("same-origin"), None, Some(ORIGIN), true),
        (Some("none"), None, Some(ORIGIN), true),
        (Some("same-site"), None, Some(ORIGIN), false),
        (Some("cross-site"), None, Some(ORIGIN), false),
        (Some("cross-site"), Some(ORIGIN), Some(ORIGIN), false),
        (None, Some("HTTP://LOCALHOST:4001"), Some(ORIGIN), true),
        (None, Some("https://evil.example"), Some(ORIGIN), false),
        (None, Some(ORIGIN), None, false),
        (None, None, Some(ORIGIN), true),
    ];

    for (fetch_site, origin, expected, allowed) in cases {
        let mut headers = HeaderMap::new();

        if let Some(fetch_site) = fetch_site {
            headers.insert("sec-fetch-site", HeaderValue::from_static(fetch_site));
        }

        if let Some(origin) = origin {
            headers.insert(header::ORIGIN, HeaderValue::from_static(origin));
        }

        assert_eq!(
            allowed,
            same_origin(&headers, expected),
            "sec-fetch-site: {fetch_site:?}, origin: {origin:?}, expected: {expected:?}"
        );
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn expected_origin_uses_host_of_host_forum(pool: PgPool) {
    let blog = cf_fixtures::ForumBuilder::new()
        .forum_type(ForumType::Blog)
        .host("blog.localhost:4001")
        .create(&pool)
        .await;
    let forum = cf_fixtures::ForumBuilder::new().create(&pool).await;
    let state = cf_fixtures::app_state(pool).await;

    assert_eq!(Some("http://blog.localhost:4001"), expected_origin(&state, Some(&blog)).as_deref());
    assert_eq!(state.config.origin(), expected_origin(&state, Some(&forum)).as_deref());
    assert_eq!(state.config.origin(), expected_origin(&state, None).as_deref());
}
