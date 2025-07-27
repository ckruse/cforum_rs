use axum::http::StatusCode;
use cf_domains::accounts::User;
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_domains::threads::Thread;
use cf_fixtures::{ForumBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

async fn forum(pool: &PgPool, slug: &str, visible: bool) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(PermissionType::Read)
        .visible(visible)
        .create(pool)
        .await
}

async fn thread(pool: &PgPool, forum: &Forum) -> Thread {
    ThreadBuilder::new()
        .forum(forum)
        .slug(format!("/2023/nov/22/{}", forum.slug))
        .create(pool)
        .await
}

async fn read_ids(pool: &PgPool, user: &User) -> Vec<i64> {
    sqlx::query_scalar("SELECT message_id FROM read_messages WHERE user_id = $1 ORDER BY message_id")
        .bind(user.user_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn post(
    app: &App,
    path: &str,
    user: Option<&User>,
    form: &[(&str, &str)],
) -> axum::http::Response<axum::body::Body> {
    let mut request = cf_fixtures::post(path).form(form);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    request.send(&app.router).await
}

#[sqlx::test(migrations = "../../migrations")]
async fn marks_only_current_forum_and_redirects_back(pool: PgPool) {
    let html = forum(&pool, "html", true).await;
    let css = forum(&pool, "css", true).await;
    let user = UserBuilder::new().create(&pool).await;
    let html_thread = thread(&pool, &html).await;
    thread(&pool, &css).await;
    let app = App::new(pool.clone()).await;

    let return_to = "http://localhost:4001/html?p=2";
    let response = post(&app, "/html/mark-all-read", Some(&user), &[("return_to", return_to)]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(return_to), super::location(&response));
    assert_eq!(vec![html_thread.message_id], read_ids(&pool, &user).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn all_forums_skips_unlisted_forums(pool: PgPool) {
    let listed = forum(&pool, "listed", true).await;
    let unlisted = forum(&pool, "unlisted", false).await;
    let user = UserBuilder::new().create(&pool).await;
    let listed_thread = thread(&pool, &listed).await;
    thread(&pool, &unlisted).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, "/all/mark-all-read", Some(&user), &[]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/all"), super::location(&response));
    assert_eq!(vec![listed_thread.message_id], read_ids(&pool, &user).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn requires_login(pool: PgPool) {
    let html = forum(&pool, "html", true).await;
    thread(&pool, &html).await;
    let app = App::new(pool).await;

    let response = post(&app, "/html/mark-all-read", None, &[]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}
