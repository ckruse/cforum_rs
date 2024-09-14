use axum::http::{StatusCode, header};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrations = "../../migrations")]
async fn every_response_has_referrer_policy(pool: PgPool) {
    let app = App::new(pool).await;

    let cases = [
        (cf_fixtures::get("/login"), StatusCode::OK),
        (cf_fixtures::get("/does-not-exist"), StatusCode::NOT_FOUND),
        (cf_fixtures::post("/logout").header("sec-fetch-site", "cross-site"), StatusCode::FORBIDDEN),
    ];

    for (request, status) in cases {
        let response = request.send(&app.router).await;

        assert_eq!(status, response.status());
        assert_eq!(
            Some("same-origin"),
            response
                .headers()
                .get(header::REFERRER_POLICY)
                .and_then(|value| value.to_str().ok()),
            "{status}"
        );
    }
}
