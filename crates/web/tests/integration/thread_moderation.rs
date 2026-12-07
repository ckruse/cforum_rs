/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

use axum::body::Body;
use axum::http::{Response, StatusCode, header};
use cf_domains::accounts::User;
use cf_domains::forums::{Forum, ForumType};
use cf_domains::groups::AccessLevel;
use cf_domains::messages::Message;
use cf_domains::threads::Thread;
use cf_fixtures::{
    ForumBuilder, GroupBuilder, GroupUserBuilder, MessageBuilder, PermissionBuilder, TagBuilder, ThreadBuilder,
    UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const SLUG: &str = "/2023/nov/24/angepinnt";

struct Setup {
    forum: Forum,
    thread: Thread,
    answer: Message,
}

async fn setup(pool: &PgPool) -> Setup {
    let forum = ForumBuilder::new()
        .slug("self")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(pool)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).slug(SLUG).create(pool).await;
    let answer = MessageBuilder::new().thread(&thread).create(pool).await;

    Setup { forum, thread, answer }
}

async fn forum_moderator(pool: &PgPool, forums: &[&Forum]) -> User {
    let user = UserBuilder::new().username("Forenmod").create(pool).await;
    let group = GroupBuilder::new().create(pool).await;
    GroupUserBuilder::new().group(&group).user(&user).create(pool).await;

    for forum in forums {
        PermissionBuilder::new()
            .group(&group)
            .forum(forum)
            .permission(AccessLevel::Moderate)
            .create(pool)
            .await;
    }

    user
}

async fn post(app: &App, setup: &Setup, user: &User, action: &str, form: &[(&str, &str)]) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;
    let path = format!("/{}{SLUG}/{action}", setup.forum.slug);

    cf_fixtures::post(&path)
        .form(form)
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

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn strangers_may_not_sticky_threads(pool: PgPool) {
    let setup = setup(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &user, "sticky", &[]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(stored(&pool, &setup.thread).await, (false, false));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_toggle_sticky_and_archive(pool: PgPool) {
    let setup = setup(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let steps = [
        ("sticky", (true, false)),
        ("no-archive", (true, true)),
        ("unsticky", (false, true)),
        ("do-archive", (false, false)),
    ];

    for (action, expected) in steps {
        let response = post(&app, &setup, &moderator, action, &[]).await;

        assert_eq!(StatusCode::SEE_OTHER, response.status(), "{action}");
        assert_eq!(stored(&pool, &setup.thread).await, expected, "{action}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_may_not_sticky_archived_threads(pool: PgPool) {
    let setup = setup(&pool).await;
    sqlx::query("UPDATE threads SET archived = true WHERE thread_id = $1")
        .bind(setup.thread.thread_id)
        .execute(&pool)
        .await
        .unwrap();
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &moderator, "sticky", &[]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(stored(&pool, &setup.thread).await, (false, false));
}

async fn target_forum(pool: &PgPool) -> Forum {
    ForumBuilder::new()
        .slug("html")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(pool)
        .await
}

async fn forum_id(pool: &PgPool, thread: &Thread) -> i64 {
    sqlx::query_scalar("SELECT forum_id FROM threads WHERE thread_id = $1")
        .bind(thread.thread_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn location(response: &Response<Body>) -> &str {
    response.headers()[header::LOCATION].to_str().unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn strangers_may_not_move_threads(pool: PgPool) {
    let setup = setup(&pool).await;
    let target = target_forum(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let forum_id_param = target.forum_id.to_string();
    let response = post(&app, &setup, &user, "move", &[("forum_id", &forum_id_param)]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(forum_id(&pool, &setup.thread).await, setup.forum.forum_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_move_threads_and_old_urls_redirect(pool: PgPool) {
    let setup = setup(&pool).await;
    let target = target_forum(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;
    let mid = setup.thread.message_id;

    let forum_id_param = target.forum_id.to_string();
    let response = post(&app, &setup, &moderator, "move", &[("forum_id", &forum_id_param)]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert!(location(&response).contains(&format!("/html{SLUG}/{mid}")));
    assert_eq!(forum_id(&pool, &setup.thread).await, target.forum_id);

    let jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE job_name = 'NotifyThreadMovedJob'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(1, jobs);

    let response = cf_fixtures::get(&format!("/self{SLUG}/{mid}")).send(&app.router).await;

    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(location(&response), format!("/html{SLUG}/{mid}"));
}

async fn split(app: &App, setup: &Setup, user: &User, forum_id: i64) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;
    let path = format!("/{}{SLUG}/{}/split", setup.forum.slug, setup.answer.message_id);
    let forum_id = forum_id.to_string();

    cf_fixtures::post(&path)
        .form(&[
            ("forum_id", forum_id.as_str()),
            ("subject", "Ein eigenes Thema"),
            ("author", setup.answer.author.as_str()),
            ("content", "abgetrennter Beitrag mit Inhalt"),
            ("tags", "css"),
        ])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn thread_and_subject(pool: &PgPool, message: &Message) -> (i64, String) {
    sqlx::query_as("SELECT thread_id, subject FROM messages WHERE message_id = $1")
        .bind(message.message_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn strangers_may_not_split_threads(pool: PgPool) {
    let setup = setup(&pool).await;
    TagBuilder::new().tag_name("css").slug("css").create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = split(&app, &setup, &user, setup.forum.forum_id).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(thread_and_subject(&pool, &setup.answer).await.0, setup.thread.thread_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_split_threads(pool: PgPool) {
    let setup = setup(&pool).await;
    let target = target_forum(&pool).await;
    TagBuilder::new().tag_name("css").slug("css").create(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;
    let mid = setup.answer.message_id;

    let response = split(&app, &setup, &moderator, target.forum_id).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let (thread_id, subject) = thread_and_subject(&pool, &setup.answer).await;
    assert_ne!(thread_id, setup.thread.thread_id);
    assert_eq!(subject, "Ein eigenes Thema");

    let new_slug: String = sqlx::query_scalar("SELECT slug FROM threads WHERE thread_id = $1")
        .bind(thread_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(location(&response).contains(&format!("/html{new_slug}/{mid}")));

    let response = cf_fixtures::get(&format!("/self{SLUG}/{mid}")).send(&app.router).await;

    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(location(&response), format!("/html{new_slug}/{mid}"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_moderators_may_not_move_into_unmoderated_forums(pool: PgPool) {
    let setup = setup(&pool).await;
    let target = target_forum(&pool).await;
    let moderator = forum_moderator(&pool, &[&setup.forum]).await;
    let app = App::new(pool.clone()).await;

    let forum_id_param = target.forum_id.to_string();
    let response = post(&app, &setup, &moderator, "move", &[("forum_id", &forum_id_param)]).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert_eq!(forum_id(&pool, &setup.thread).await, setup.forum.forum_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_moderators_move_into_moderated_forums(pool: PgPool) {
    let setup = setup(&pool).await;
    let target = target_forum(&pool).await;
    let moderator = forum_moderator(&pool, &[&setup.forum, &target]).await;
    let app = App::new(pool.clone()).await;

    let forum_id_param = target.forum_id.to_string();
    let response = post(&app, &setup, &moderator, "move", &[("forum_id", &forum_id_param)]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(forum_id(&pool, &setup.thread).await, target.forum_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_moderators_may_not_split_into_unmoderated_forums(pool: PgPool) {
    let setup = setup(&pool).await;
    let target = target_forum(&pool).await;
    TagBuilder::new().tag_name("css").slug("css").create(&pool).await;
    let moderator = forum_moderator(&pool, &[&setup.forum]).await;
    let app = App::new(pool.clone()).await;

    let response = split(&app, &setup, &moderator, target.forum_id).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert_eq!(thread_and_subject(&pool, &setup.answer).await.0, setup.thread.thread_id);
}

async fn blog_forum(pool: &PgPool) -> Forum {
    ForumBuilder::new()
        .slug("blog")
        .forum_type(ForumType::Blog)
        .user_access(AccessLevel::Write)
        .create(pool)
        .await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_may_not_move_into_blog_forums(pool: PgPool) {
    let setup = setup(&pool).await;
    let target = blog_forum(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let forum_id_param = target.forum_id.to_string();
    let response = post(&app, &setup, &moderator, "move", &[("forum_id", &forum_id_param)]).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert_eq!(forum_id(&pool, &setup.thread).await, setup.forum.forum_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_may_not_split_into_blog_forums(pool: PgPool) {
    let setup = setup(&pool).await;
    let target = blog_forum(&pool).await;
    TagBuilder::new().tag_name("css").slug("css").create(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = split(&app, &setup, &moderator, target.forum_id).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert_eq!(thread_and_subject(&pool, &setup.answer).await.0, setup.thread.thread_id);
}
