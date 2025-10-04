use axum::body::Body;
use axum::http::{Response, StatusCode};
use cf_domains::accounts::User;
use cf_domains::badges::BadgeType;
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_domains::threads::Thread;
use cf_fixtures::{BadgeBuilder, BadgeUserBuilder, ForumBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const SLUG: &str = "/2023/nov/24/angepinnt";

struct Setup {
    forum: Forum,
    thread: Thread,
}

async fn setup(pool: &PgPool) -> Setup {
    let forum = ForumBuilder::new()
        .slug("self")
        .standard_permission(PermissionType::Write)
        .create(pool)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).slug(SLUG).create(pool).await;
    MessageBuilder::new().thread(&thread).create(pool).await;

    Setup { forum, thread }
}

async fn moderator(pool: &PgPool) -> User {
    let user = UserBuilder::new().username("Moderator").create(pool).await;
    let badge = BadgeBuilder::new()
        .badge_type(BadgeType::ModeratorTools)
        .create(pool)
        .await;
    BadgeUserBuilder::new().user(&user).badge(&badge).create(pool).await;

    user
}

async fn post(app: &App, setup: &Setup, user: &User, action: &str) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;
    let path = format!("/{}{SLUG}/{action}", setup.forum.slug);

    cf_fixtures::post(&path)
        .form(&[])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn stored(pool: &PgPool, thread: &Thread) -> (bool, bool) {
    sqlx::query_as("SELECT sticky, COALESCE(flags->>'no-archive' = 'yes', false) FROM threads WHERE thread_id = $1")
        .bind(thread.thread_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
async fn strangers_may_not_sticky_threads(pool: PgPool) {
    let setup = setup(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &user, "sticky").await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(stored(&pool, &setup.thread).await, (false, false));
}

#[sqlx::test(migrations = "../../migrations")]
async fn moderators_toggle_sticky_and_archive(pool: PgPool) {
    let setup = setup(&pool).await;
    let moderator = moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let steps = [
        ("sticky", (true, false)),
        ("no-archive", (true, true)),
        ("unsticky", (false, true)),
        ("do-archive", (false, false)),
    ];

    for (action, expected) in steps {
        let response = post(&app, &setup, &moderator, action).await;

        assert_eq!(StatusCode::SEE_OTHER, response.status(), "{action}");
        assert_eq!(stored(&pool, &setup.thread).await, expected, "{action}");
    }
}
