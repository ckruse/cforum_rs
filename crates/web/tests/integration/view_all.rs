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
use cf_domains::groups::PermissionType;
use cf_domains::threads::Thread;
use cf_fixtures::{
    ForumBuilder, GroupBuilder, GroupUserBuilder, MessageBuilder, PermissionBuilder, ThreadBuilder, UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

struct Setup {
    moderated: Forum,
    other: Forum,
    moderated_thread: Thread,
    other_thread: Thread,
    moderated_deleted: Thread,
    other_deleted: Thread,
    moderator: User,
    author: User,
}

async fn public_forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(PermissionType::Read)
        .create(pool)
        .await
}

async fn forum_moderator(pool: &PgPool, forum: &Forum) -> User {
    let user = UserBuilder::new().username("Forenmod").create(pool).await;
    let group = GroupBuilder::new().create(pool).await;
    GroupUserBuilder::new().group(&group).user(&user).create(pool).await;
    PermissionBuilder::new()
        .group(&group)
        .forum(forum)
        .permission(PermissionType::Moderate)
        .create(pool)
        .await;

    user
}

async fn thread(pool: &PgPool, forum: &Forum, slug: &str, subject: &str, author: &User, deleted: bool) -> Thread {
    ThreadBuilder::new()
        .forum(forum)
        .slug(slug)
        .message(
            MessageBuilder::new()
                .subject(subject)
                .user_id(author.user_id)
                .deleted(deleted),
        )
        .create(pool)
        .await
}

async fn setup(pool: &PgPool) -> Setup {
    let moderated = public_forum(pool, "moderiert").await;
    let other = public_forum(pool, "fremd").await;
    let moderator = forum_moderator(pool, &moderated).await;
    let author = UserBuilder::new().username("Autorin").create(pool).await;

    let moderated_thread = thread(pool, &moderated, "/2025/nov/17/mod-sichtbar", "Mod sichtbar", &author, false).await;
    let other_thread = thread(pool, &other, "/2025/nov/17/fremd-sichtbar", "Fremd sichtbar", &author, false).await;
    let moderated_deleted =
        thread(pool, &moderated, "/2025/nov/17/mod-geloescht", "Mod geloescht", &author, true).await;
    let other_deleted = thread(pool, &other, "/2025/nov/17/fremd-geloescht", "Fremd geloescht", &author, true).await;

    Setup {
        moderated,
        other,
        moderated_thread,
        other_thread,
        moderated_deleted,
        other_deleted,
        moderator,
        author,
    }
}

async fn get(app: &App, path: &str, user: &User) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;
    cf_fixtures::get(path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn get_body(app: &App, path: &str, user: &User) -> String {
    let response = get(app, path, user).await;
    assert_eq!(StatusCode::OK, response.status(), "{path}");

    super::body_text(response).await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn group_moderator_sees_deleted_threads_only_from_moderated_forums(pool: PgPool) {
    let s = setup(&pool).await;
    let app = App::new(pool).await;

    let body = get_body(&app, "/all?view_all=yes", &s.moderator).await;

    assert!(body.contains("Mod geloescht"));
    assert!(!body.contains("Fremd geloescht"));
    assert!(body.contains("Mod sichtbar"));
    assert!(body.contains("Fremd sichtbar"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn group_moderator_gets_admin_actions_only_for_moderated_forums(pool: PgPool) {
    let s = setup(&pool).await;
    let app = App::new(pool).await;

    let body = get_body(&app, "/all?view_all=yes", &s.moderator).await;

    assert!(body.contains(&format!("/{}{}/sticky", s.moderated.slug, s.moderated_thread.slug)));
    assert!(!body.contains(&format!("/{}{}/sticky", s.other.slug, s.other_thread.slug)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn group_moderator_gets_view_all_toggle_on_all(pool: PgPool) {
    let s = setup(&pool).await;
    let app = App::new(pool).await;

    let body = get_body(&app, "/all", &s.moderator).await;

    assert!(body.contains("view_all=yes"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn posting_view_on_all_hides_deleted_messages_of_other_forums(pool: PgPool) {
    let s = setup(&pool).await;
    let app = App::new(pool).await;

    let other = format!("/all{}/{}?view_all=yes", s.other_deleted.slug, s.other_deleted.message_id);
    let response = get(&app, &other, &s.moderator).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());

    let moderated = format!("/all{}/{}?view_all=yes", s.moderated_deleted.slug, s.moderated_deleted.message_id);
    let response = get(&app, &moderated, &s.moderator).await;
    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());

    let in_forum =
        format!("/{}{}/{}?view_all=yes", s.moderated.slug, s.moderated_deleted.slug, s.moderated_deleted.message_id);
    let body = get_body(&app, &in_forum, &s.moderator).await;
    assert!(body.contains("Mod geloescht"));

    let in_other_forum =
        format!("/{}{}/{}?view_all=yes", s.other.slug, s.other_deleted.slug, s.other_deleted.message_id);
    let response = get(&app, &in_other_forum, &s.moderator).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn profile_messages_show_deleted_messages_only_from_moderated_forums(pool: PgPool) {
    let s = setup(&pool).await;
    let app = App::new(pool).await;

    let body = get_body(&app, &format!("/users/{}/messages?view_all=yes", s.author.user_id), &s.moderator).await;

    assert!(body.contains("Mod geloescht"));
    assert!(!body.contains("Fremd geloescht"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_still_sees_deleted_threads_of_all_forums(pool: PgPool) {
    let s = setup(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool).await;

    let body = get_body(&app, "/all?view_all=yes", &admin).await;

    assert!(body.contains("Mod geloescht"));
    assert!(body.contains("Fremd geloescht"));
    assert!(body.contains(&format!("/{}{}/sticky", s.other.slug, s.other_thread.slug)));
}
