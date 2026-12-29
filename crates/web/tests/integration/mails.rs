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
use cf_domains::groups::AccessLevel;
use cf_domains::messages::Flags;
use cf_domains::priv_messages::PrivMessage;
use cf_domains::settings::Notify;
use cf_fixtures::{
    ForumBuilder, MessageBuilder, OptionsBuilder, PrivMessageBuilder, SettingsBuilder, ThreadBuilder, UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, NEW_MAIL_FORM};

async fn post(app: &App, path: &str, user: &User, form: &[(&str, &str)]) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::post(path)
        .form(form)
        .cookie(super::session_cookie(session))
        .cookie(super::form_cookie(&app.state.config, NEW_MAIL_FORM, 10))
        .send(&app.router)
        .await
}

async fn received_mail(pool: &PgPool, owner: &User, sender: &User) -> PrivMessage {
    PrivMessageBuilder::new()
        .owner(owner)
        .recipient_id(owner.user_id)
        .recipient_name(owner.username.clone())
        .sender_id(sender.user_id)
        .sender_name(sender.username.clone())
        .subject("Frage")
        .body("Erste Zeile\n\nZweite Zeile")
        .create(pool)
        .await
}

async fn mails_of(pool: &PgPool, owner: &User) -> Vec<(String, String, bool)> {
    sqlx::query_as("SELECT subject, body, is_read FROM priv_messages WHERE owner_id = $1 ORDER BY priv_message_id")
        .bind(owner.user_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn mailer_jobs(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE job_name = 'PrivMessageMailerJob'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn anonymous_users_are_forbidden(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/mails").send(&app.router).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn foreign_threads_are_not_found(pool: PgPool) {
    let owner = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;
    let mail = PrivMessageBuilder::new().owner(&owner).create(&pool).await;
    let app = App::new(pool).await;

    let response = super::get_as(&app, &other, &format!("/mails/{}", mail.thread_id)).await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_stores_both_copies_and_mails_only_on_request(pool: PgPool) {
    let sender = UserBuilder::new().username("Alice").create(&pool).await;
    let silent = UserBuilder::new().username("Bob").create(&pool).await;
    let notified = UserBuilder::new()
        .username("Carol")
        .email("carol@example.org")
        .create(&pool)
        .await;
    SettingsBuilder::new()
        .user_id(notified.user_id)
        .options(OptionsBuilder::new().notify_on_new_mail(Some(Notify::Email)).build())
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let response =
        post(&app, "/mails", &sender, &[("recipient", "bob"), ("subject", "Hallo"), ("body", "Hi Bob")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(vec![("Hallo".to_owned(), "Hi Bob".to_owned(), false)], mails_of(&pool, &silent).await);
    assert_eq!(vec![("Hallo".to_owned(), "Hi Bob".to_owned(), true)], mails_of(&pool, &sender).await);
    assert_eq!(0, mailer_jobs(&pool).await);

    post(&app, "/mails", &sender, &[("recipient", "Carol"), ("subject", "Hallo"), ("body", "Hi Carol")]).await;

    assert_eq!(1, mailer_jobs(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_rejects_unknown_recipients_and_oneself(pool: PgPool) {
    let sender = UserBuilder::new().username("Alice").create(&pool).await;
    let app = App::new(pool.clone()).await;

    for recipient in ["Niemand", "Alice"] {
        let response =
            post(&app, "/mails", &sender, &[("recipient", recipient), ("subject", "Hallo"), ("body", "Text")]).await;

        assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    }

    assert_eq!(Vec::<(String, String, bool)>::new(), mails_of(&pool, &sender).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_marks_the_thread_read(pool: PgPool) {
    let owner = UserBuilder::new().create(&pool).await;
    let sender = UserBuilder::new().create(&pool).await;
    let mail = received_mail(&pool, &owner, &sender).await;
    let app = App::new(pool.clone()).await;

    let response = super::get_as(&app, &owner, &format!("/mails/{}", mail.thread_id)).await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(vec![("Frage".to_owned(), mail.body, true)], mails_of(&pool, &owner).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn answers_quote_the_parent_unless_disabled(pool: PgPool) {
    let owner = UserBuilder::new().create(&pool).await;
    let sender = UserBuilder::new().create(&pool).await;
    let mail = received_mail(&pool, &owner, &sender).await;
    let app = App::new(pool).await;

    let quoted =
        super::body_text(super::get_as(&app, &owner, &format!("/mails/new?parent_id={}", mail.priv_message_id)).await)
            .await;
    let unquoted = super::body_text(
        super::get_as(&app, &owner, &format!("/mails/new?parent_id={}&quote=no", mail.priv_message_id)).await,
    )
    .await;

    assert!(quoted.contains("&#62; Erste Zeile\n&#62;\n&#62; Zweite Zeile"));
    assert!(quoted.contains("RE: Frage"));
    assert!(!unquoted.contains("&#62; Erste Zeile"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deleting_a_thread_needs_confirmation(pool: PgPool) {
    let owner = UserBuilder::new().create(&pool).await;
    let sender = UserBuilder::new().create(&pool).await;
    let mail = received_mail(&pool, &owner, &sender).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/mails/{}/delete", mail.thread_id);

    let response = post(&app, &path, &owner, &[]).await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(1, mails_of(&pool, &owner).await.len());

    let response = post(&app, &path, &owner, &[("confirmed", "1")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Vec::<(String, String, bool)>::new(), mails_of(&pool, &owner).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn authors_of_visible_deleted_messages_can_be_contacted(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("self")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(&pool)
        .await;
    let author = UserBuilder::new().username("Autor").create(&pool).await;
    let reader = UserBuilder::new().create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let with_reason = ThreadBuilder::new()
        .forum(&forum)
        .message(
            MessageBuilder::new()
                .user_id(author.user_id)
                .deleted(true)
                .flags(Flags {
                    reason: Some("spam".to_owned()),
                    mentions: Vec::new(),
                    no_answer_admin: None,
                    no_answer: false,
                    accepted: false,
                }),
        )
        .create(&pool)
        .await;
    let without_reason = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().user_id(author.user_id).deleted(true))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let visible = format!("/mails/new?message_id={}", with_reason.message_id);
    let hidden = format!("/mails/new?message_id={}", without_reason.message_id);

    let response = super::get_as(&app, &reader, &visible).await;
    assert_eq!(StatusCode::OK, response.status());

    let response = super::get_as(&app, &reader, &format!("{hidden}&view_all=yes")).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());

    let response = super::get_as(&app, &admin, &hidden).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());

    let response = super::get_as(&app, &admin, &format!("{hidden}&view_all=yes")).await;
    assert_eq!(StatusCode::OK, response.status());
}
