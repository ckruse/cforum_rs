use axum::http::StatusCode;
use cf_domains::groups::PermissionType;
use cf_fixtures::{ForumBuilder, InvisibleThreadBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrations = "../../migrations")]
async fn lists_only_threads_hidden_by_the_user(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("hiding")
        .standard_permission(PermissionType::Read)
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;

    let hidden = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/hidden")
        .create(&pool)
        .await;
    let visible = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/visible")
        .create(&pool)
        .await;
    let hidden_by_other = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/hidden-by-other")
        .create(&pool)
        .await;

    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&hidden)
        .create(&pool)
        .await;
    InvisibleThreadBuilder::new()
        .user(&other)
        .thread(&hidden_by_other)
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get("/invisible")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains(&format!("id=\"t{}\"", hidden.thread_id)));
    assert!(!body.contains(&format!("id=\"t{}\"", visible.thread_id)));
    assert!(!body.contains(&format!("id=\"t{}\"", hidden_by_other.thread_id)));
    assert!(body.contains("/hiding/2024/nov/17/hidden/unhide"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn is_forbidden_for_anonymous_users(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/invisible").send(&app.router).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}
