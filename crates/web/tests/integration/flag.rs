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
use cf_domains::forums::Forum;
use cf_domains::messages::{Flags, Message};
use cf_domains::threads::Thread;
use cf_fixtures::{MessageBuilder, ThreadBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, FLAG_FORM, public_forum};

const SLUG: &str = "/2024/nov/23/gemeldet";

struct Setup {
    forum: Forum,
    thread: Thread,
    message: Message,
}

async fn setup(pool: &PgPool, archived: bool) -> Setup {
    let forum = public_forum(pool, "self").await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .archived(archived)
        .create(pool)
        .await;
    let message = MessageBuilder::new().thread(&thread).create(pool).await;

    Setup { forum, thread, message }
}

fn flag_path(setup: &Setup, message: &Message) -> String {
    format!("/{}{SLUG}/{}/flag", setup.forum.slug, message.message_id)
}

async fn post_message(app: &App, setup: &Setup, message: &Message, form: &[(&str, &str)]) -> Response<Body> {
    cf_fixtures::post(&flag_path(setup, message))
        .cookie(super::form_cookie(&app.state.config, FLAG_FORM, 10))
        .form(form)
        .send(&app.router)
        .await
}

async fn post(app: &App, setup: &Setup, form: &[(&str, &str)]) -> Response<Body> {
    post_message(app, setup, &setup.message, form).await
}

async fn entries(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM moderation_queue")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn mail_jobs(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE job_name = 'ModerationMailerJob'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn anonymous_users_flag_messages(pool: PgPool) {
    let setup = setup(&pool, false).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &[("reason", "spam")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(entries(&pool).await, 1);
    assert_eq!(mail_jobs(&pool).await, 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn archived_messages_cannot_be_flagged(pool: PgPool) {
    let setup = setup(&pool, true).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &[("reason", "spam")]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(entries(&pool).await, 0);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn custom_reason_requires_text(pool: PgPool) {
    let setup = setup(&pool, false).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &[("reason", "custom"), ("custom_reason", "  ")]).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert_eq!(entries(&pool).await, 0);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn missing_reason_marks_the_radios_invalid(pool: PgPool) {
    let setup = setup(&pool, false).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &[]).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains(r#"value="spam" aria-invalid="true""#), "{body}");
    assert!(!body.contains(r#"aria-describedby="reason-errors""#), "{body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn flags_without_form_cookie_are_rejected(pool: PgPool) {
    let setup = setup(&pool, false).await;
    let app = App::new(pool.clone()).await;

    let response = cf_fixtures::post(&flag_path(&setup, &setup.message))
        .form(&[("reason", "spam")])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(entries(&pool).await, 0);
    assert_eq!(mail_jobs(&pool).await, 0);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn anonymous_flags_are_rate_limited(pool: PgPool) {
    let setup = setup(&pool, false).await;
    let app = App::new(pool.clone()).await;

    for _ in 0..5 {
        let message = MessageBuilder::new().thread(&setup.thread).create(&pool).await;
        let response = post_message(&app, &setup, &message, &[("reason", "spam")]).await;
        assert_eq!(StatusCode::SEE_OTHER, response.status());
    }

    let response = post(&app, &setup, &[("reason", "spam")]).await;

    assert_eq!(StatusCode::TOO_MANY_REQUESTS, response.status());
    assert_eq!(entries(&pool).await, 5);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deleted_messages_can_be_flagged_when_visible(pool: PgPool) {
    let setup = setup(&pool, false).await;
    let hidden = MessageBuilder::new()
        .thread(&setup.thread)
        .deleted(true)
        .create(&pool)
        .await;
    let visible = MessageBuilder::new()
        .thread(&setup.thread)
        .deleted(true)
        .flags(Flags {
            reason: Some("spam".to_owned()),
            mentions: Vec::new(),
            no_answer_admin: None,
            no_answer: false,
            accepted: false,
        })
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;
    let form = [("reason", "custom"), ("custom_reason", "Kein Spam")];

    let response = post_message(&app, &setup, &hidden, &form).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());
    assert_eq!(entries(&pool).await, 0);

    let response = post_message(&app, &setup, &visible, &form).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(entries(&pool).await, 1);
}
