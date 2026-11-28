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
use cf_fixtures::{
    ForumBuilder, GroupBuilder, GroupUserBuilder, MessageBuilder, ModerationQueueEntryBuilder, PermissionBuilder,
    ThreadBuilder, UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

async fn forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .standard_permission(PermissionType::Write)
        .create(pool)
        .await
}

async fn flagged(pool: &PgPool, forum: &Forum, subject: &str, cleared: bool) -> (Message, i64) {
    let thread = ThreadBuilder::new().forum(forum).create(pool).await;
    let message = MessageBuilder::new()
        .thread(&thread)
        .subject(subject)
        .create(pool)
        .await;

    let entry_id = queue_entry(pool, message.message_id, cleared).await;

    (message, entry_id)
}

async fn flagged_root(pool: &PgPool, forum: &Forum, subject: &str) -> (i64, i64) {
    let thread = ThreadBuilder::new()
        .forum(forum)
        .message(MessageBuilder::new().subject(subject))
        .create(pool)
        .await;

    let entry_id = queue_entry(pool, thread.message_id, false).await;

    (thread.thread_id, entry_id)
}

async fn queue_entry(pool: &PgPool, message_id: i64, cleared: bool) -> i64 {
    let entry = ModerationQueueEntryBuilder::new().message_id(message_id);

    let entry = if cleared {
        entry.cleared(true).resolution_action("manual").closer_name("Closer")
    } else {
        entry
    };

    entry.create(pool).await
}

async fn thread_no_archive(pool: &PgPool, thread_id: i64) -> Option<String> {
    sqlx::query_scalar("SELECT flags->>'no-archive' FROM threads WHERE thread_id = $1")
        .bind(thread_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn forum_moderator(pool: &PgPool, forums: &[&Forum]) -> User {
    let user = UserBuilder::new().username("Forenmod").create(pool).await;
    let group = GroupBuilder::new().create(pool).await;
    GroupUserBuilder::new().group(&group).user(&user).create(pool).await;

    for forum in forums {
        PermissionBuilder::new()
            .group(&group)
            .forum(forum)
            .permission(PermissionType::Moderate)
            .create(pool)
            .await;
    }

    user
}

async fn get(app: &App, user: Option<&User>, path: &str) -> Response<Body> {
    let request = cf_fixtures::get(path);

    let request = match user {
        Some(user) => {
            let session = super::logged_in_session(&app.store, user).await;
            request.cookie(super::session_cookie(session))
        }
        None => request,
    };

    request.send(&app.router).await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_is_forbidden_for_anonymous_users(pool: PgPool) {
    let app = App::new(pool).await;
    let response = get(&app, None, "/moderation").await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_is_forbidden_for_non_moderators(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let response = get(&app, Some(&user), "/moderation").await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_lists_entries_of_moderated_forums_only(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let other = forum(&pool, "other").await;
    let moderator = forum_moderator(&pool, &[&own]).await;

    let (open_message, open_id) = flagged(&pool, &own, "Offener Fall", false).await;
    let (_, solved_id) = flagged(&pool, &own, "Gelöster Fall", true).await;
    flagged(&pool, &other, "Fremder Fall", false).await;

    let app = App::new(pool).await;
    let response = get(&app, Some(&moderator), "/moderation").await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("Offener Fall"));
    assert!(body.contains("Gelöster Fall"));
    assert!(!body.contains("Fremder Fall"));
    assert!(body.contains("Dieser Beitrag wurde gemeldet: Beitrag ist Spam."));
    assert!(body.contains(&format!(
        "href=\"http://localhost:4001/moderation/{open_id}\" aria-describedby=\"m{}-title\">lösen</a>",
        open_message.message_id
    )));
    assert!(!body.contains(&format!("href=\"http://localhost:4001/moderation/{solved_id}\"")));
    assert!(body.contains("Dieser Moderations-Fall wurde durch Closer geklärt: manueller Eingriff"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_open_lists_only_open_entries(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;

    flagged(&pool, &own, "Offener Fall", false).await;
    flagged(&pool, &own, "Gelöster Fall", true).await;

    let app = App::new(pool).await;
    let response = get(&app, Some(&moderator), "/moderation/open").await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("Offener Fall"));
    assert!(!body.contains("Gelöster Fall"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_open_is_forbidden_for_non_moderators(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let response = get(&app, Some(&user), "/moderation/open").await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn header_links_moderation_queue_with_open_count(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let user = UserBuilder::new().username("Normalo").create(&pool).await;

    flagged(&pool, &own, "Offen 1", false).await;
    flagged(&pool, &own, "Offen 2", false).await;
    flagged(&pool, &own, "Gelöst", true).await;

    let app = App::new(pool).await;

    let body = super::body_text(get(&app, Some(&moderator), "/moderation").await).await;
    assert!(body.contains(
        "href=\"http://localhost:4001/moderation/open\">2<span class=\"visually-hidden\"> offene \
         Moderations-Fälle</span></a>"
    ));

    let body = super::body_text(get(&app, Some(&user), "/all").await).await;
    assert!(!body.contains("Moderations-Queue"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_is_not_found_beyond_last_page(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    flagged(&pool, &own, "Offener Fall", false).await;

    let app = App::new(pool).await;
    let response = get(&app, Some(&moderator), "/moderation?p=2").await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_shows_content_of_deleted_messages(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let thread = ThreadBuilder::new().forum(&own).create(&pool).await;
    let message = MessageBuilder::new()
        .thread(&thread)
        .deleted(true)
        .content("Geheimer Spam-Text")
        .create(&pool)
        .await;

    ModerationQueueEntryBuilder::new().message(&message).create(&pool).await;

    let app = App::new(pool).await;
    let body = super::body_text(get(&app, Some(&moderator), "/moderation").await).await;

    assert!(body.contains("Geheimer Spam-Text"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_links_closer_of_solved_entries(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let closer = UserBuilder::new().username("Rolf").create(&pool).await;
    let (message, _) = flagged(&pool, &own, "Gelöster Fall", true).await;

    sqlx::query("UPDATE moderation_queue SET closer_id = $1, closer_name = 'Rolf' WHERE message_id = $2")
        .bind(closer.user_id)
        .bind(message.message_id)
        .execute(&pool)
        .await
        .unwrap();

    let app = App::new(pool).await;
    let body = super::body_text(get(&app, Some(&moderator), "/moderation").await).await;

    assert!(body.contains(&format!(
        "<a href=\"http://localhost:4001/users/{}\">Rolf</a> geklärt: manueller Eingriff",
        closer.user_id
    )));
}

async fn post(app: &App, user: &User, path: &str, form: &[(&str, &str)]) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::post(path)
        .form(form)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn stored_entry(pool: &PgPool, entry_id: i64) -> (bool, Option<String>, Option<i64>, Option<String>) {
    sqlx::query_as(
        "SELECT cleared, resolution_action, closer_id, closer_name FROM moderation_queue WHERE \
         moderation_queue_entry_id = $1",
    )
    .bind(entry_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_renders_form_for_open_entries(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let (_, entry_id) = flagged(&pool, &own, "Offener Fall", false).await;

    let app = App::new(pool).await;
    let response = get(&app, Some(&moderator), &format!("/moderation/{entry_id}")).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("Offener Fall"));
    assert!(body.contains("name=\"resolution_action\""));
    assert!(body.contains("value=\"spam\" checked"));
    assert!(!body.contains(">lösen</a>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_has_no_form_for_solved_entries(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let (_, entry_id) = flagged(&pool, &own, "Gelöster Fall", true).await;

    let app = App::new(pool).await;
    let body = super::body_text(get(&app, Some(&moderator), &format!("/moderation/{entry_id}")).await).await;

    assert!(body.contains("Gelöster Fall"));
    assert!(!body.contains("name=\"resolution_action\""));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_checks_access(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let other = forum(&pool, "other").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let user = UserBuilder::new().username("Normalo").create(&pool).await;
    let (_, foreign_id) = flagged(&pool, &other, "Fremder Fall", false).await;

    let app = App::new(pool).await;

    let response = get(&app, Some(&moderator), &format!("/moderation/{foreign_id}")).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());

    let response = get(&app, Some(&moderator), "/moderation/999999").await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());

    let response = get(&app, Some(&user), &format!("/moderation/{foreign_id}")).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_requires_action_and_resolution(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let (_, entry_id) = flagged(&pool, &own, "Offener Fall", false).await;

    let app = App::new(pool.clone()).await;
    let response = post(&app, &moderator, &format!("/moderation/{entry_id}"), &[("resolution_action", "")]).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("Bitte wählen Sie eine Aktion."));
    assert!(body.contains("Bitte geben Sie eine Begründung an."));
    assert_eq!(stored_entry(&pool, entry_id).await, (false, None, None, None));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_without_intervention_solves_entry(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let (message, entry_id) = flagged(&pool, &own, "Offener Fall", false).await;

    let app = App::new(pool.clone()).await;
    let response = post(
        &app,
        &moderator,
        &format!("/moderation/{entry_id}"),
        &[
            ("resolution_action", "none"),
            ("resolution", "harmlos"),
            ("reason", "spam"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(super::location(&response), Some("http://localhost:4001/moderation/open"));
    assert_eq!(
        stored_entry(&pool, entry_id).await,
        (true, Some("none".to_owned()), Some(moderator.user_id), Some("Forenmod".to_owned()))
    );

    let deleted: bool = sqlx::query_scalar("SELECT deleted FROM messages WHERE message_id = $1")
        .bind(message.message_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!deleted);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_delete_removes_message_and_answers(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let (message, entry_id) = flagged(&pool, &own, "Spam", false).await;
    let thread = sqlx::query_as::<_, cf_domains::threads::Thread>("SELECT * FROM threads WHERE thread_id = $1")
        .bind(message.thread_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let answer = MessageBuilder::new()
        .thread(&thread)
        .parent(&message)
        .create(&pool)
        .await;

    let app = App::new(pool.clone()).await;
    let response = post(
        &app,
        &moderator,
        &format!("/moderation/{entry_id}"),
        &[
            ("resolution_action", "delete"),
            ("resolution", "eindeutig Spam"),
            ("reason", "spam"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let rows: Vec<(i64, bool, Option<String>)> = sqlx::query_as(
        "SELECT message_id, deleted, flags->>'reason' FROM messages WHERE message_id = ANY($1) ORDER BY message_id",
    )
    .bind(vec![message.message_id, answer.message_id])
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(
        rows,
        vec![
            (message.message_id, true, Some("spam".to_owned())),
            (answer.message_id, true, None)
        ]
    );
    assert_eq!(stored_entry(&pool, entry_id).await.1, Some("delete".to_owned()));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_close_forbids_answers(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let (message, entry_id) = flagged(&pool, &own, "Streit", false).await;

    let app = App::new(pool.clone()).await;
    let response = post(
        &app,
        &moderator,
        &format!("/moderation/{entry_id}"),
        &[
            ("resolution_action", "close"),
            ("resolution", "reicht"),
            ("reason", "custom"),
            ("custom_reason", "Bitte sachlich bleiben"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let flags: (Option<String>, Option<String>) =
        sqlx::query_as("SELECT flags->>'no-answer-admin', flags->>'reason' FROM messages WHERE message_id = $1")
            .bind(message.message_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    assert_eq!(flags, (Some("yes".to_owned()), Some("Bitte sachlich bleiben".to_owned())));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_no_archive_flags_thread(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let (message, entry_id) = flagged(&pool, &own, "Nicht archivieren", false).await;

    let app = App::new(pool.clone()).await;
    let response = post(
        &app,
        &moderator,
        &format!("/moderation/{entry_id}"),
        &[("resolution_action", "no-archive"), ("resolution", "weg damit")],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let flag: Option<String> = sqlx::query_scalar("SELECT flags->>'no-archive' FROM threads WHERE thread_id = $1")
        .bind(message.thread_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(flag, Some("yes".to_owned()));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_does_not_change_solved_entries(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let (_, entry_id) = flagged(&pool, &own, "Gelöster Fall", true).await;

    let app = App::new(pool.clone()).await;
    let response = post(
        &app,
        &moderator,
        &format!("/moderation/{entry_id}"),
        &[
            ("resolution_action", "delete"),
            ("resolution", "doch löschen"),
            ("reason", "spam"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(super::location(&response), Some(format!("http://localhost:4001/moderation/{entry_id}").as_str()));
    assert_eq!(stored_entry(&pool, entry_id).await, (true, Some("manual".to_owned()), None, Some("Closer".to_owned())));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_moderators_may_not_delete_without_public_reason(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let (_, entry_id) = flagged(&pool, &own, "Offener Fall", false).await;

    let app = App::new(pool.clone()).await;
    let response = post(
        &app,
        &moderator,
        &format!("/moderation/{entry_id}"),
        &[
            ("resolution_action", "delete"),
            ("resolution", "ohne Grund"),
            ("reason", "none"),
        ],
    )
    .await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(stored_entry(&pool, entry_id).await.0, false);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deleting_root_can_also_forbid_archiving(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let (with_flag, with_flag_entry) = flagged_root(&pool, &own, "Spam-Thread").await;
    let (without_flag, without_flag_entry) = flagged_root(&pool, &own, "Anderer Spam-Thread").await;

    let app = App::new(pool.clone()).await;

    let body = super::body_text(get(&app, Some(&moderator), &format!("/moderation/{with_flag_entry}")).await).await;
    assert!(body.contains("name=\"no_archive\" type=\"checkbox\""));

    let response = post(
        &app,
        &moderator,
        &format!("/moderation/{with_flag_entry}"),
        &[
            ("resolution_action", "delete"),
            ("resolution", "Spam"),
            ("reason", "spam"),
            ("no_archive", "no"),
            ("no_archive", "yes"),
        ],
    )
    .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(thread_no_archive(&pool, with_flag).await, Some("yes".to_owned()));

    let response = post(
        &app,
        &moderator,
        &format!("/moderation/{without_flag_entry}"),
        &[
            ("resolution_action", "delete"),
            ("resolution", "Spam"),
            ("reason", "spam"),
            ("no_archive", "no"),
        ],
    )
    .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_ne!(thread_no_archive(&pool, without_flag).await.as_deref(), Some("yes"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn answers_do_not_offer_forbidding_archiving(pool: PgPool) {
    let own = forum(&pool, "self").await;
    let moderator = forum_moderator(&pool, &[&own]).await;
    let (message, entry_id) = flagged(&pool, &own, "Antwort", false).await;

    let app = App::new(pool.clone()).await;

    let body = super::body_text(get(&app, Some(&moderator), &format!("/moderation/{entry_id}")).await).await;
    assert!(!body.contains("name=\"no_archive\""));

    let response = post(
        &app,
        &moderator,
        &format!("/moderation/{entry_id}"),
        &[
            ("resolution_action", "delete"),
            ("resolution", "Spam"),
            ("reason", "spam"),
            ("no_archive", "yes"),
        ],
    )
    .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_ne!(thread_no_archive(&pool, message.thread_id).await.as_deref(), Some("yes"));
}
