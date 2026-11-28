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
use cf_domains::messages::{Flags, Message};
use cf_domains::threads::Thread;
use cf_fixtures::{ForumBuilder, MessageBuilder, MessageTagBuilder, TagBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, NEW_ANSWER_FORM};

const SLUG: &str = "/2023/nov/19/antworten";
const CONTENT: &str = "Probiere es mal mit justify-content: center.";

#[derive(Debug, sqlx::FromRow)]
struct StoredMessage {
    message_id: i64,
    parent_id: Option<i64>,
    user_id: Option<i64>,
    uuid: Option<String>,
    author: String,
    subject: String,
    content: String,
}

struct Setup {
    forum: Forum,
    thread: Thread,
    parent: Message,
}

async fn setup(pool: &PgPool, archived: bool, flags: Flags) -> Setup {
    let forum = ForumBuilder::new()
        .slug("self")
        .standard_permission(PermissionType::Write)
        .create(pool)
        .await;

    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .archived(archived)
        .message(MessageBuilder::new().subject("Flexbox zentrieren").author("Hans Hase"))
        .create(pool)
        .await;

    let parent = MessageBuilder::new()
        .thread(&thread)
        .author("Rolf B")
        .subject("Flexbox zentrieren")
        .content("Erste Zeile\n\nZweite Zeile\n\n-- \nSignatur")
        .flags(flags)
        .create(pool)
        .await;

    let tag = TagBuilder::new().tag_name("css").slug("css").create(pool).await;
    MessageTagBuilder::new().message(&parent).tag(&tag).create(pool).await;

    Setup { forum, thread, parent }
}

fn answer_path(setup: &Setup) -> String {
    format!("/self{SLUG}/{}/new", setup.parent.message_id)
}

fn answer_form() -> Vec<(&'static str, &'static str)> {
    vec![
        ("subject", "Flexbox zentrieren"),
        ("author", "Jörg Müller"),
        ("content", CONTENT),
        ("tags", "css"),
    ]
}

async fn post_answer(app: &App, path: &str, user: Option<&User>, form: &[(&str, &str)]) -> Response<Body> {
    let mut request = cf_fixtures::post(path)
        .cookie(super::form_cookie(&app.state.config, NEW_ANSWER_FORM, 10))
        .form(form);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    request.send(&app.router).await
}

async fn answers(pool: &PgPool, parent: &Message) -> Vec<StoredMessage> {
    sqlx::query_as(
        r#"
        SELECT message_id, parent_id, user_id, uuid, author, subject, content
        FROM messages
        WHERE parent_id = $1
        ORDER BY message_id
        "#,
    )
    .bind(parent.message_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn anonymous_users_answer_messages(pool: PgPool) {
    let setup = setup(&pool, false, Flags::default()).await;
    let app = App::new(pool.clone()).await;

    let response = post_answer(&app, &answer_path(&setup), None, &answer_form()).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let answers = answers(&pool, &setup.parent).await;
    assert_eq!(1, answers.len());

    let answer = &answers[0];
    let expected =
        cf_domains::paths::message_url(&app.state.config, Some(&setup.forum), &setup.thread, answer.message_id);

    assert_eq!(Some(expected.as_str()), super::location(&response));
    assert_eq!(Some(serde_json::json!("Beitrag erfolgreich gespeichert.")), super::flash(&app.store, &response).await);
    assert_eq!(Some(setup.parent.message_id), answer.parent_id);
    assert_eq!(None, answer.user_id);
    assert!(answer.uuid.is_some());
    assert_eq!("Jörg Müller", answer.author);
    assert_eq!("Flexbox zentrieren", answer.subject);
    assert_eq!(CONTENT, answer.content);

    let jobs: Vec<(String, serde_json::Value)> = sqlx::query_as("SELECT job_name, payload FROM jobs ORDER BY job_name")
        .fetch_all(&pool)
        .await
        .unwrap();
    let payload = serde_json::json!({ "message_id": answer.message_id });

    assert_eq!(
        vec![
            ("IndexMessageImagesJob".to_owned(), payload.clone()),
            ("IndexMessageJob".to_owned(), payload.clone()),
            ("NotifyNewMessageJob".to_owned(), payload)
        ],
        jobs
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn signed_in_users_answer_with_their_username_and_subscribe_the_parent(pool: PgPool) {
    let setup = setup(&pool, false, Flags::default()).await;
    let user = UserBuilder::new().username("Gunnar").create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post_answer(&app, &answer_path(&setup), Some(&user), &answer_form()).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let answer = &answers(&pool, &setup.parent).await[0];
    assert_eq!(Some(user.user_id), answer.user_id);
    assert_eq!(None, answer.uuid);
    assert_eq!("Gunnar", answer.author);

    let subscriptions: Vec<i64> = sqlx::query_scalar("SELECT message_id::bigint FROM subscriptions WHERE user_id = $1")
        .bind(user.user_id)
        .fetch_all(&pool)
        .await
        .unwrap();

    assert_eq!(vec![setup.parent.message_id], subscriptions);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn the_form_is_prefilled_from_the_parent(pool: PgPool) {
    let setup = setup(&pool, false, Flags::default()).await;
    let app = App::new(pool.clone()).await;

    let response = cf_fixtures::get(&format!("{}?with_quote=yes", answer_path(&setup)))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains(r#"value="Flexbox zentrieren""#), "subject missing in {body}");
    assert!(body.contains(r#"value="css""#), "tag missing in {body}");
    assert!(body.contains("&#62; Erste Zeile\n&#62;\n&#62; Zweite Zeile</textarea>"), "quote missing in {body}");
    assert!(body.contains("<p>Zweite Zeile</p>"), "parent missing in {body}");
    assert!(!body.contains("cf-voting-area"), "voting shown in {body}");
    assert!(!body.contains("Beitrag im Thread-Baum"), "forum links shown in {body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn invalid_answers_and_previews_are_not_saved(pool: PgPool) {
    let setup = setup(&pool, false, Flags::default()).await;
    let app = App::new(pool.clone()).await;

    let mut invalid = answer_form();
    invalid.retain(|(name, _)| *name != "content");
    invalid.push(("content", "kurz"));

    let response = post_answer(&app, &answer_path(&setup), None, &invalid).await;
    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("Der Beitragstext muss mindestens 10 Zeichen lang sein."), "error missing in {body}");

    let mut preview = answer_form();
    preview.push(("preview", "yes"));

    let response = post_answer(&app, &answer_path(&setup), None, &preview).await;
    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("Vorschau Ihres Beitrags"), "preview missing in {body}");
    assert!(!body.contains("<p>Zweite Zeile</p>"), "parent shown in {body}");

    assert!(answers(&pool, &setup.parent).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn closed_messages_cannot_be_answered(pool: PgPool) {
    let archived = setup(&pool, true, Flags::default()).await;
    let app = App::new(pool.clone()).await;

    let response = cf_fixtures::get(&answer_path(&archived)).send(&app.router).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());

    let response = post_answer(&app, &answer_path(&archived), None, &answer_form()).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());

    assert!(answers(&pool, &archived.parent).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn no_answer_messages_cannot_be_answered(pool: PgPool) {
    let flags = Flags {
        no_answer: true,
        mentions: Vec::new(),
        no_answer_admin: None,
        accepted: false,
        flagged: None,
        flagged_dup_url: None,
        reason: None,
        custom_reason: None,
    };
    let setup = setup(&pool, false, flags).await;
    let app = App::new(pool.clone()).await;

    let response = cf_fixtures::get(&answer_path(&setup)).send(&app.router).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn answers_without_form_cookie_are_rejected(pool: PgPool) {
    let setup = setup(&pool, false, Flags::default()).await;
    let app = App::new(pool.clone()).await;

    let response = cf_fixtures::post(&answer_path(&setup))
        .form(&answer_form())
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert!(answers(&pool, &setup.parent).await.is_empty());
}
