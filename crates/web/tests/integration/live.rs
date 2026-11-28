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

use axum::http::StatusCode;
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_domains::live::{Affected, LiveEvent};
use cf_domains::messages::jobs::NotifyNewMessageJob;
use cf_fixtures::{ForumBuilder, MessageBuilder, SubscriptionBuilder, TagBuilder, ThreadBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, NEW_THREAD_FORM};

async fn create_forum(pool: &PgPool, slug: &str, permission: PermissionType) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(permission)
        .create(pool)
        .await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn websocket_rejects_foreign_origins(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/ws")
        .without_header("sec-fetch-site")
        .header("origin", "https://evil.example.org")
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn entry_renders_visible_threads(pool: PgPool) {
    let forum = create_forum(&pool, "self", PermissionType::Read).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().subject("Live"))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let response = cf_fixtures::get(&format!("/self/threads/{}/entry", thread.thread_id))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains(&format!("id=\"t{}\"", thread.thread_id)), "missing thread in {body}");
    assert!(!body.contains("<html"), "fragment must not contain the layout: {body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn entry_is_empty_for_threads_outside_the_list(pool: PgPool) {
    let forum = create_forum(&pool, "self", PermissionType::Read).await;
    let other = create_forum(&pool, "other", PermissionType::Read).await;
    let archived = ThreadBuilder::new().forum(&forum).archived(true).create(&pool).await;
    let foreign = ThreadBuilder::new().forum(&other).create(&pool).await;
    let app = App::new(pool).await;

    for thread_id in [archived.thread_id, foreign.thread_id] {
        let response = cf_fixtures::get(&format!("/self/threads/{thread_id}/entry"))
            .send(&app.router)
            .await;

        assert_eq!(StatusCode::NO_CONTENT, response.status());
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn entry_is_not_found_in_unreadable_forums(pool: PgPool) {
    let forum = create_forum(&pool, "secret", PermissionType::KnownRead).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let app = App::new(pool).await;

    let response = cf_fixtures::get(&format!("/secret/threads/{}/entry", thread.thread_id))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_threads_are_published(pool: PgPool) {
    let forum = create_forum(&pool, "self", PermissionType::Write).await;
    TagBuilder::new().tag_name("css").slug("css").create(&pool).await;
    let app = App::new(pool).await;
    let mut events = app.state.live.subscribe();

    let response = cf_fixtures::post("/self/new")
        .cookie(super::form_cookie(&app.state.config, NEW_THREAD_FORM, 10))
        .form(&[
            ("subject", "Eine Frage zu CSS"),
            ("author", "Hans Hase"),
            ("content", "Wie zentriere ich ein Element mit Flexbox?"),
            ("tags", "css"),
        ])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let event = events.try_recv().expect("an event should be published");
    let LiveEvent::MessageCreated {
        forum_id, new_thread, ..
    } = *event
    else {
        panic!("unexpected event {event:?}");
    };

    assert_eq!((forum.forum_id, true), (forum_id, new_thread));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn notifications_are_published_to_recipients(pool: PgPool) {
    let forum = create_forum(&pool, "self", PermissionType::Write).await;
    let subscriber = UserBuilder::new().username("subscriber").create(&pool).await;
    let author = UserBuilder::new().username("author").create(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .user_id(author.user_id)
        .author(&author.username)
        .subject("Flexbox")
        .create(&pool)
        .await;

    SubscriptionBuilder::new()
        .user(&subscriber)
        .message_id(thread.message_id)
        .create(&pool)
        .await;

    let state = cf_fixtures::app_state(pool.clone()).await;
    let mut events = state.live.subscribe();

    NotifyNewMessageJob {
        message_id: answer.message_id,
    }
    .execute(state, &cf_fixtures::job_model::<NotifyNewMessageJob>())
    .await
    .expect("notifications should be created");

    let event = events.try_recv().expect("an event should be published");
    let LiveEvent::NotificationsCreated(ref notifications) = *event else {
        panic!("unexpected event {event:?}");
    };

    let user_ids = notifications.iter().map(|n| n.user_id).collect::<Vec<_>>();
    assert_eq!(vec![subscriber.user_id], user_ids);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn logout_closes_live_connections(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let mut events = app.state.live.subscribe();

    let response = cf_fixtures::post("/logout")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let event = events.try_recv().expect("an event should be published");
    let LiveEvent::AccessChanged {
        affected: Affected::Users(ref users),
        ..
    } = *event
    else {
        panic!("unexpected event {event:?}");
    };

    assert_eq!(vec![user.user_id], *users);
}
