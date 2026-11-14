use axum::http::{StatusCode, header};
use cf_domains::forums::ForumType;
use cf_domains::groups::PermissionType;
use cf_fixtures::ForumBuilder;
use pretty_assertions::{assert_eq, assert_ne};
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn rejects_cross_origin_writes(pool: PgPool) {
    let app = App::new(pool).await;

    let rejected = cf_fixtures::post("/logout")
        .header("sec-fetch-site", "cross-site")
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::FORBIDDEN, rejected.status());

    let allowed = cf_fixtures::post("/logout").send(&app.router).await;
    assert_eq!(StatusCode::SEE_OTHER, allowed.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn allows_cross_origin_reads(pool: PgPool) {
    let app = App::new(pool).await;

    let requests = [
        ("GET", cf_fixtures::get("/login")),
        ("HEAD", cf_fixtures::head("/login")),
        ("OPTIONS", cf_fixtures::options("/login")),
    ];

    for (method, request) in requests {
        let response = request.header("sec-fetch-site", "cross-site").send(&app.router).await;

        assert_ne!(StatusCode::FORBIDDEN, response.status(), "{method}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn checks_origin_against_requested_host(pool: PgPool) {
    ForumBuilder::new()
        .slug("blog")
        .forum_type(ForumType::Blog)
        .host("blog.localhost:4001")
        .standard_permission(PermissionType::Read)
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let config = &app.state.config;
    let forum_origin = config.origin().unwrap();
    let blog_origin = "http://blog.localhost:4001";
    let blog_host = "blog.localhost:4001";
    let forum_host = forum_origin.split_once("://").unwrap().1;

    let cases = [
        (forum_host, forum_origin, StatusCode::SEE_OTHER),
        (forum_host, blog_origin, StatusCode::FORBIDDEN),
        (blog_host, blog_origin, StatusCode::NOT_FOUND),
        (blog_host, forum_origin, StatusCode::FORBIDDEN),
    ];

    for (host, origin, status) in cases {
        let response = cf_fixtures::post("/logout")
            .without_header("sec-fetch-site")
            .header(header::HOST, host)
            .header(header::ORIGIN, origin)
            .send(&app.router)
            .await;

        assert_eq!(status, response.status(), "host: {host}, origin: {origin}");
    }
}
