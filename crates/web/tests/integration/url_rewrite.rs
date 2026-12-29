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
use axum::http::{Response, StatusCode};
use cf_domains::accounts::User;
use cf_domains::forums::Forum;
use cf_domains::groups::AccessLevel;
use cf_domains::threads::Thread;
use cf_fixtures::{ForumBuilder, InvisibleThreadBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use jiff::civil::date;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const BASE: &str = "http://localhost:4001";

async fn forum(pool: &PgPool) -> Forum {
    ForumBuilder::new()
        .slug("self")
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(pool)
        .await
}

async fn archived_thread(pool: &PgPool, forum: &Forum, slug: &str, tid: i64, year: i16, month: i8) -> Thread {
    ThreadBuilder::new()
        .forum(forum)
        .slug(slug)
        .tid(tid)
        .archived(true)
        .created_at(date(year, month, 1).at(12, 0, 0, 0))
        .create(pool)
        .await
}

fn message_url(forum: &Forum, thread: &Thread, message_id: i64) -> String {
    format!("{BASE}/{}{}/{message_id}#m{message_id}", forum.slug, thread.slug)
}

async fn get(app: &App, path: &str, user: Option<&User>) -> Response<Body> {
    let mut request = cf_fixtures::get(path);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    request.send(&app.router).await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn message_shortcut_redirects_temporarily_into_the_forum(pool: PgPool) {
    let forum = forum(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/m")
        .create(&pool)
        .await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let app = App::new(pool).await;

    let response = get(&app, &format!("/m{}", answer.message_id), None).await;

    assert_eq!(StatusCode::FOUND, response.status());
    assert_eq!(Some(message_url(&forum, &thread, answer.message_id).as_str()), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn message_shortcut_keeps_view_all(pool: PgPool) {
    let forum = forum(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/m")
        .create(&pool)
        .await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool).await;
    let mid = thread.message_id;

    let response = get(&app, &format!("/m{mid}?view_all=yes"), Some(&admin)).await;

    assert_eq!(StatusCode::FOUND, response.status());
    assert_eq!(
        Some(format!("{BASE}/{}{}/{mid}?view_all=yes#m{mid}", forum.slug, thread.slug).as_str()),
        super::location(&response)
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn message_shortcut_to_deleted_or_unknown_message_is_not_found(pool: PgPool) {
    let forum = forum(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/m")
        .create(&pool)
        .await;
    let deleted = MessageBuilder::new().thread(&thread).deleted(true).create(&pool).await;
    let app = App::new(pool).await;

    let response = get(&app, &format!("/m{}", deleted.message_id), None).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());

    let response = get(&app, "/m999999", None).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn message_shortcut_finds_hidden_threads(pool: PgPool) {
    let forum = forum(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/m")
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let response = get(&app, &format!("/m{}", thread.message_id), Some(&user)).await;

    assert_eq!(StatusCode::FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn old_message_ids_redirect_permanently(pool: PgPool) {
    let forum = forum(&pool).await;
    let thread = archived_thread(&pool, &forum, "/2004/jan/1/old", 123, 2004, 1).await;
    let message = MessageBuilder::new().thread(&thread).mid(456).create(&pool).await;
    let app = App::new(pool).await;

    let response = get(&app, "/?t=123&m=456", None).await;

    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(Some(message_url(&forum, &thread, message.message_id).as_str()), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn old_archive_thread_redirects_permanently(pool: PgPool) {
    let forum = forum(&pool).await;
    let thread = archived_thread(&pool, &forum, "/2004/jan/1/old", 123, 2004, 1).await;
    let app = App::new(pool).await;

    let response = get(&app, "/archiv/2004/t123.htm", None).await;

    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(Some(message_url(&forum, &thread, thread.message_id).as_str()), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn old_archive_thread_is_narrowed_by_month(pool: PgPool) {
    let forum = forum(&pool).await;
    archived_thread(&pool, &forum, "/2004/jan/1/january", 123, 2004, 1).await;
    let march = archived_thread(&pool, &forum, "/2004/mar/1/march", 123, 2004, 3).await;
    let app = App::new(pool).await;

    let response = get(&app, "/archiv/2004/3/t123.htm", None).await;

    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(Some(message_url(&forum, &march, march.message_id).as_str()), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn ambiguous_old_archive_thread_shows_a_choice(pool: PgPool) {
    let forum = forum(&pool).await;
    archived_thread(&pool, &forum, "/2004/jan/1/first", 123, 2004, 1).await;
    archived_thread(&pool, &forum, "/2004/jan/2/second", 123, 2004, 1).await;
    archived_thread(&pool, &forum, "/2005/jan/1/other-year", 123, 2005, 1).await;
    let app = App::new(pool).await;

    let response = get(&app, "/archiv/2004/t123.htm", None).await;
    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("Thread auswählen"));
    assert!(body.contains("/2004/jan/1/first"));
    assert!(body.contains("/2004/jan/2/second"));
    assert!(!body.contains("/2005/jan/1/other-year"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn old_archive_indexes_redirect_permanently(pool: PgPool) {
    let app = App::new(pool).await;

    let response = get(&app, "/archiv", None).await;
    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(Some(format!("{BASE}/all/archive").as_str()), super::location(&response));

    let response = get(&app, "/archiv/2004", None).await;
    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(Some(format!("{BASE}/all/2004").as_str()), super::location(&response));

    let response = get(&app, "/archiv/2004/3", None).await;
    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(Some(format!("{BASE}/all/2004/mar").as_str()), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn trailing_slash_redirects_permanently(pool: PgPool) {
    let app = App::new(pool).await;

    let response = get(&app, "/archiv/2004/3/t123/?a=b", None).await;
    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(Some("/archiv/2004/3/t123?a=b"), super::location(&response));

    let response = get(&app, "//example.com/", None).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn old_archive_thread_without_t_prefix_redirects_permanently(pool: PgPool) {
    let forum = forum(&pool).await;
    let thread = archived_thread(&pool, &forum, "/2004/mar/1/march", 123, 2004, 3).await;
    let app = App::new(pool).await;

    let response = get(&app, "/archiv/2004/3/123", None).await;

    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(Some(message_url(&forum, &thread, thread.message_id).as_str()), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn old_thread_feeds_redirect_permanently(pool: PgPool) {
    let forum = forum(&pool).await;
    let thread = archived_thread(&pool, &forum, "/2015/jul/16/old", 123, 2015, 7).await;
    let app = App::new(pool).await;

    for format in ["rss", "atom"] {
        let response = get(&app, &format!("/self/2015/jul/16/old.{format}"), None).await;
        let feed_url = format!("{BASE}/self/feeds/{format}/{}", thread.thread_id);

        assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
        assert_eq!(Some(feed_url.as_str()), super::location(&response));
    }

    let response = get(&app, "/self/2015/jul/16/unknown.rss", None).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());
}
