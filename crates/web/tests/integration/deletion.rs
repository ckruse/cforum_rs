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
use cf_domains::messages::Message;
use cf_fixtures::{ForumBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const SLUG: &str = "/2023/nov/23/loeschen";

struct Setup {
    forum: Forum,
    message: Message,
}

async fn setup(pool: &PgPool) -> Setup {
    let forum = ForumBuilder::new()
        .slug("self")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(pool)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).slug(SLUG).create(pool).await;
    let message = MessageBuilder::new().thread(&thread).create(pool).await;

    Setup { forum, message }
}

async fn delete(app: &App, setup: &Setup, user: &User, form: &[(&str, &str)]) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;
    let path = format!("/{}{SLUG}/{}/delete", setup.forum.slug, setup.message.message_id);

    cf_fixtures::post(&path)
        .form(form)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn stored(pool: &PgPool, message: &Message) -> (bool, Option<String>) {
    sqlx::query_as("SELECT deleted, flags->>'reason' FROM messages WHERE message_id = $1")
        .bind(message.message_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn strangers_may_not_delete(pool: PgPool) {
    let setup = setup(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = delete(&app, &setup, &user, &[("reason", "spam")]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(stored(&pool, &setup.message).await, (false, None));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_delete_with_public_reason(pool: PgPool) {
    let setup = setup(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = delete(&app, &setup, &moderator, &[("reason", "custom"), ("custom_reason", "Doppelpost")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(stored(&pool, &setup.message).await, (true, Some("Doppelpost".to_owned())));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn only_admins_delete_without_public_reason(pool: PgPool) {
    let setup = setup(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = delete(&app, &setup, &moderator, &[("reason", "none")]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(stored(&pool, &setup.message).await, (false, None));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deleting_root_can_also_forbid_archiving(pool: PgPool) {
    let setup = setup(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;
    let session = super::logged_in_session(&app.store, &moderator).await;
    let root_path = format!("/{}{SLUG}/{}/delete", setup.forum.slug, setup.message.parent_id.unwrap());
    let answer_path = format!("/{}{SLUG}/{}/delete", setup.forum.slug, setup.message.message_id);

    let root_page = cf_fixtures::get(&root_path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert!(
        super::body_text(root_page)
            .await
            .contains("name=\"no_archive\" type=\"checkbox\"")
    );

    let answer_page = cf_fixtures::get(&answer_path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert!(!super::body_text(answer_page).await.contains("name=\"no_archive\""));

    let response = cf_fixtures::post(&root_path)
        .form(&[("reason", "spam"), ("no_archive", "no"), ("no_archive", "yes")])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let flag: Option<String> = sqlx::query_scalar("SELECT flags->>'no-archive' FROM threads WHERE thread_id = $1")
        .bind(setup.message.thread_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(flag, Some("yes".to_owned()));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deleting_without_reason_redirects_to_the_parent(pool: PgPool) {
    let setup = setup(&pool).await;
    let admin = super::admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = delete(&app, &setup, &admin, &[("reason", "none")]).await;

    let parent = format!("/self{SLUG}/{}", setup.message.parent_id.unwrap());
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert!(super::location(&response).is_some_and(|l| l.contains(&parent)), "{:?}", super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_delete_in_archived_threads(pool: PgPool) {
    let setup = setup(&pool).await;
    sqlx::query("UPDATE threads SET archived = true WHERE thread_id = $1")
        .bind(setup.message.thread_id)
        .execute(&pool)
        .await
        .unwrap();
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;
    let session = super::logged_in_session(&app.store, &moderator).await;
    let root_path = format!("/{}{SLUG}/{}/delete", setup.forum.slug, setup.message.parent_id.unwrap());

    let root_page = cf_fixtures::get(&root_path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert!(!super::body_text(root_page).await.contains("name=\"no_archive\""));

    let response = delete(&app, &setup, &moderator, &[("reason", "spam")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert!(stored(&pool, &setup.message).await.0);
}
