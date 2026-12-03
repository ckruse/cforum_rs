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
use cf_domains::messages::Message;
use cf_fixtures::{ForumBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const SLUG: &str = "/2023/nov/23/gesperrt";

struct Setup {
    forum: Forum,
    message: Message,
}

async fn setup(pool: &PgPool) -> Setup {
    let forum = ForumBuilder::new()
        .slug("self")
        .standard_permission(PermissionType::Write)
        .create(pool)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).slug(SLUG).create(pool).await;
    let message = MessageBuilder::new().thread(&thread).create(pool).await;

    Setup { forum, message }
}

async fn post(app: &App, setup: &Setup, user: &User, action: &str, form: &[(&str, &str)]) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;
    let path = format!("/{}{SLUG}/{}/{action}", setup.forum.slug, setup.message.message_id);

    cf_fixtures::post(&path)
        .form(form)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn post_json(app: &App, setup: &Setup, user: &User, action: &str, form: &[(&str, &str)]) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;
    let path = format!("/{}{SLUG}/{}/{action}", setup.forum.slug, setup.message.message_id);

    cf_fixtures::post(&path)
        .form(form)
        .header("accept", "application/json")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn json_message(response: Response<Body>) -> String {
    let body: serde_json::Value = serde_json::from_str(&super::body_text(response).await).unwrap();

    body["message"].as_str().unwrap_or_default().to_owned()
}

async fn deleted(pool: &PgPool, message: &Message) -> bool {
    sqlx::query_scalar("SELECT deleted FROM messages WHERE message_id = $1")
        .bind(message.message_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn stored(pool: &PgPool, message: &Message) -> (Option<String>, Option<String>) {
    sqlx::query_as("SELECT flags->>'no-answer-admin', flags->>'reason' FROM messages WHERE message_id = $1")
        .bind(message.message_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn strangers_may_not_forbid_answers(pool: PgPool) {
    let setup = setup(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &user, "no-answer", &[("reason", "spam")]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(stored(&pool, &setup.message).await, (None, None));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_forbid_and_allow_answers(pool: PgPool) {
    let setup = setup(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &moderator, "no-answer", &[("reason", "off-topic")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(stored(&pool, &setup.message).await, (Some("yes".to_owned()), Some("off-topic".to_owned())));

    let response = post(&app, &setup, &moderator, "answer", &[]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(stored(&pool, &setup.message).await, (None, None));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn json_requests_forbid_and_allow_answers(pool: PgPool) {
    let setup = setup(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post_json(&app, &setup, &moderator, "no-answer", &[("reason", "spam")]).await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(None, super::flash(&app.store, &response).await);
    assert_eq!(json_message(response).await, "Antworten auf den Beitrag wurden verboten.");

    let response = post_json(&app, &setup, &moderator, "answer", &[]).await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(json_message(response).await, "Antworten auf den Beitrag sind wieder erlaubt.");
    assert_eq!(stored(&pool, &setup.message).await, (None, None));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn json_requests_delete_and_restore(pool: PgPool) {
    let setup = setup(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post_json(&app, &setup, &moderator, "delete", &[("reason", "spam")]).await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(json_message(response).await, "Der Beitrag wurde gelöscht.");
    assert!(deleted(&pool, &setup.message).await);

    let response = post_json(&app, &setup, &moderator, "restore", &[]).await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(json_message(response).await, "Der Beitrag wurde wiederhergestellt.");
    assert!(!deleted(&pool, &setup.message).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn restoring_returns_to_the_given_page(pool: PgPool) {
    let setup = setup(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    post(&app, &setup, &moderator, "delete", &[("reason", "spam")]).await;
    let response = post(&app, &setup, &moderator, "restore", &[("return_to", "/self")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        super::location(&response),
        Some(format!("http://localhost:4001/self#t{}", setup.message.thread_id).as_str())
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_may_not_forbid_answers_in_archived_threads(pool: PgPool) {
    let setup = setup(&pool).await;
    sqlx::query("UPDATE threads SET archived = true WHERE thread_id = $1")
        .bind(setup.message.thread_id)
        .execute(&pool)
        .await
        .unwrap();
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &moderator, "no-answer", &[("reason", "off-topic")]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(stored(&pool, &setup.message).await, (None, None));
}
