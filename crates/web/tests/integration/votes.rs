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
use cf_domains::badges::{Badge, BadgeType};
use cf_domains::forums::Forum;
use cf_domains::groups::AccessLevel;
use cf_domains::messages::Message;
use cf_fixtures::{BadgeBuilder, BadgeUserBuilder, ForumBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const SLUG: &str = "/2024/nov/24/bewertet";

struct Setup {
    forum: Forum,
    starter: User,
    root: Message,
    answer: Message,
}

async fn setup(pool: &PgPool) -> Setup {
    let forum = ForumBuilder::new()
        .slug("self")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(pool)
        .await;
    let starter = UserBuilder::new().create(pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .message(MessageBuilder::new().user_id(starter.user_id))
        .create(pool)
        .await;
    let root = sqlx::query_as("SELECT * FROM messages WHERE message_id = $1")
        .bind(thread.message_id)
        .fetch_one(pool)
        .await
        .unwrap();
    let answer = MessageBuilder::new().thread(&thread).create(pool).await;

    Setup {
        forum,
        starter,
        root,
        answer,
    }
}

async fn badge(pool: &PgPool, badge_type: BadgeType) -> Badge {
    BadgeBuilder::new().badge_type(badge_type).create(pool).await
}

async fn voter(pool: &PgPool, score: i32, badge: &Badge) -> User {
    let user = UserBuilder::new().score(score).create(pool).await;
    BadgeUserBuilder::new().user(&user).badge(badge).create(pool).await;

    user
}

fn message_path(setup: &Setup, message: &Message) -> String {
    format!("/{}{SLUG}/{}", setup.forum.slug, message.message_id)
}

async fn post(app: &App, setup: &Setup, user: &User, message: &Message, action: &str) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::post(&format!("{}/{action}", message_path(setup, message)))
        .form(&[])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn withdraw(app: &App, setup: &Setup, user: &User, message: &Message, action: &str) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::post(&format!("{}/{action}", message_path(setup, message)))
        .form(&[("withdraw", "yes")])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn post_json(app: &App, setup: &Setup, user: &User, message: &Message, action: &str) -> serde_json::Value {
    let session = super::logged_in_session(&app.store, user).await;

    let response = cf_fixtures::post(&format!("{}/{action}", message_path(setup, message)))
        .form(&[])
        .header(header::ACCEPT, "application/json")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());
    serde_json::from_str(&super::body_text(response).await).unwrap()
}

async fn counters(pool: &PgPool, message: &Message) -> (i32, i32) {
    sqlx::query_as("SELECT upvotes, downvotes FROM messages WHERE message_id = $1")
        .bind(message.message_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn accepted(pool: &PgPool, message: &Message) -> Option<String> {
    sqlx::query_scalar("SELECT flags->>'accepted' FROM messages WHERE message_id = $1")
        .bind(message.message_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn upvoting_needs_the_badge_and_marks_the_button_pressed(pool: PgPool) {
    let setup = setup(&pool).await;
    let stranger = UserBuilder::new().create(&pool).await;
    let upvoter = voter(&pool, 10, &badge(&pool, BadgeType::Upvote).await).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &stranger, &setup.root, "upvote").await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());

    let response = post(&app, &setup, &upvoter, &setup.root, "upvote").await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!((1, 0), counters(&pool, &setup.root).await);

    let response = post(&app, &setup, &upvoter, &setup.root, "upvote").await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!((1, 0), counters(&pool, &setup.root).await);

    let session = super::logged_in_session(&app.store, &upvoter).await;
    let response = cf_fixtures::get(&message_path(&setup, &setup.root))
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    let body = super::body_text(response).await;
    assert!(body.contains(r#"class="vote-button vote-up" aria-pressed="true""#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn voting_area_is_only_shown_to_users_who_may_vote(pool: PgPool) {
    let setup = setup(&pool).await;
    let upvoter = voter(&pool, 10, &badge(&pool, BadgeType::Upvote).await).await;
    let app = App::new(pool.clone()).await;

    let response = cf_fixtures::get(&message_path(&setup, &setup.answer))
        .send(&app.router)
        .await;
    let body = super::body_text(response).await;
    assert!(!body.contains("cf-voting-area bottom"), "voting shown in {body}");

    let session = super::logged_in_session(&app.store, &upvoter).await;
    let response = cf_fixtures::get(&message_path(&setup, &setup.answer))
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    let body = super::body_text(response).await;
    assert!(body.contains("cf-voting-area bottom"), "voting missing in {body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn downvotes_need_a_positive_score_but_may_always_be_withdrawn(pool: PgPool) {
    let setup = setup(&pool).await;
    let badge = badge(&pool, BadgeType::Downvote).await;
    let broke = voter(&pool, 0, &badge).await;
    let downvoter = voter(&pool, 1, &badge).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &broke, &setup.root, "downvote").await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());

    let response = post(&app, &setup, &downvoter, &setup.root, "downvote").await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!((0, 1), counters(&pool, &setup.root).await);

    let response = withdraw(&app, &setup, &downvoter, &setup.root, "downvote").await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!((0, 0), counters(&pool, &setup.root).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn only_the_thread_starter_accepts_answers(pool: PgPool) {
    let setup = setup(&pool).await;
    let stranger = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &stranger, &setup.answer, "accept").await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());

    let response = post(&app, &setup, &setup.starter, &setup.answer, "accept").await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("yes".to_owned()), accepted(&pool, &setup.answer).await);

    let response = post(&app, &setup, &setup.starter, &setup.answer, "unaccept").await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(None, accepted(&pool, &setup.answer).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn downvoting_refreshes_the_cached_score(pool: PgPool) {
    let setup = setup(&pool).await;
    let downvoter = voter(&pool, 1, &badge(&pool, BadgeType::Downvote).await).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &downvoter, &setup.root, "downvote").await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let response = post(&app, &setup, &downvoter, &setup.answer, "downvote").await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn json_requests_get_the_new_voting_state(pool: PgPool) {
    let setup = setup(&pool).await;
    let upvoter = voter(&pool, 10, &badge(&pool, BadgeType::Upvote).await).await;
    let app = App::new(pool.clone()).await;

    let result = post_json(&app, &setup, &upvoter, &setup.root, "upvote").await;
    assert_eq!("+1", result["score"]);
    assert_eq!("up", result["vote"]);
    assert_eq!("10", result["user_score"]);

    let result = post_json(&app, &setup, &setup.starter, &setup.answer, "accept").await;
    assert_eq!(true, result["accepted"]);
    assert!(result["accept_url"].as_str().unwrap().ends_with("/unaccept"));
}
