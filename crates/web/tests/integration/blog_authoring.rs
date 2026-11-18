use axum::http::header;
use cf_domains::forums::{Forum, ForumType};
use cf_domains::groups::PermissionType;
use cf_fixtures::{ForumBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;
use tower_sessions::SessionStore;

use super::App;

const BLOG_HOST: &str = "blog.localhost:4001";
const BLOG: &str = "http://blog.localhost:4001";
const SLUG: &str = "/2026/nov/05/ein-artikel";

async fn blog_forum(pool: &PgPool, standard_permission: PermissionType) -> Forum {
    ForumBuilder::new()
        .slug("weblog")
        .forum_type(ForumType::Blog)
        .host(BLOG_HOST)
        .standard_permission(standard_permission)
        .create(pool)
        .await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn login_returns_to_the_blog(pool: PgPool) {
    blog_forum(&pool, PermissionType::Write).await;
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("secret")
        .create(&pool)
        .await;

    let blog_url = format!("{BLOG}{SLUG}");

    for (return_to, expected) in [
        (blog_url.as_str(), blog_url.as_str()),
        ("https://evil.example/", "http://localhost:4001/"),
    ] {
        let response = cf_fixtures::post("/login")
            .form(&[("login", "luke"), ("password", "secret"), ("return_to", return_to)])
            .send(&app.router)
            .await;

        assert_eq!(Some(expected), super::location(&response), "{return_to}");
    }

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get(&format!("/login?return_to={blog_url}"))
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(Some(blog_url.as_str()), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn logout_works_on_the_blog_host(pool: PgPool) {
    blog_forum(&pool, PermissionType::Write).await;
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let session = super::logged_in_session(&app.store, &user).await;

    let response = cf_fixtures::post("/logout")
        .header(header::HOST, BLOG_HOST)
        .header("sec-fetch-site", "same-origin")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(Some(format!("{BLOG}/").as_str()), super::location(&response));
    assert!(app.store.load(&session).await.unwrap().is_none());
}
