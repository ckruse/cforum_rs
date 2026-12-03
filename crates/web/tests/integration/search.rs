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
use cf_domains::AppState;
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_domains::search::IndexMessageJob;
use cf_domains::threads::Thread;
use cf_fixtures::{ForumBuilder, InterestingMessageBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, robots};

async fn readable_forum(pool: &PgPool) -> Forum {
    ForumBuilder::new()
        .slug("searching")
        .standard_permission(PermissionType::Read)
        .create(pool)
        .await
}

async fn index(state: &AppState, message_id: i64) {
    IndexMessageJob { message_id }
        .execute(state.clone(), &cf_fixtures::job_model::<IndexMessageJob>())
        .await
        .expect("message should be indexed");
}

fn forum_section(state: &AppState, forum: &Forum) -> i32 {
    state
        .search_sections()
        .iter()
        .find(|section| section.forum_id == Some(forum.forum_id))
        .expect("section should exist")
        .search_section_id
}

async fn indexed_thread(app: &App, forum: &Forum, subject: &str) -> Thread {
    let message = MessageBuilder::new().subject(subject).content("Inhalt");
    let thread = ThreadBuilder::new()
        .forum(forum)
        .message(message)
        .create(&app.state.pool)
        .await;

    index(&app.state, thread.message_id).await;

    thread
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn shows_the_form_without_a_term(pool: PgPool) {
    let app = App::new(pool).await;
    let response = cf_fixtures::get("/search").send(&app.router).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("name=\"search[term]\""));
    assert!(!body.contains("Suchergebnisse"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn rejects_an_empty_term(pool: PgPool) {
    let app = App::new(pool).await;
    let response = cf_fixtures::get("/search?search%5Bterm%5D=+").send(&app.router).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn finds_messages_and_escapes_the_headlines(pool: PgPool) {
    let forum = readable_forum(&pool).await;
    let app = App::new(pool).await;
    indexed_thread(&app, &forum, "Flexbox & Co").await;
    indexed_thread(&app, &forum, "Grid").await;

    let section = forum_section(&app.state, &forum);
    let uri = format!("/search?search%5Bterm%5D=flexbox&search%5Bsections%5D%5B%5D={section}");
    let response = cf_fixtures::get(&uri).send(&app.router).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("1 Suchergebnisse"));
    assert!(body.contains("<mark>Flexbox</mark> &#38; Co"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn header_searches_the_current_forum(pool: PgPool) {
    let forum = readable_forum(&pool).await;
    let app = App::new(pool).await;
    indexed_thread(&app, &forum, "Flexbox").await;

    let section = forum_section(&app.state, &forum);
    let response = cf_fixtures::get("/searching").send(&app.router).await;
    let body = super::body_text(response).await;

    assert!(body.contains(&format!("<input type=\"hidden\" name=\"search[sections][]\" value=\"{section}\">")));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn searches_interesting_messages(pool: PgPool) {
    let forum = readable_forum(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;
    let flexbox = indexed_thread(&app, &forum, "Flexbox").await;
    let grid = indexed_thread(&app, &forum, "Grid").await;

    for thread in [&flexbox, &grid] {
        InterestingMessageBuilder::new()
            .user(&user)
            .message_id(thread.message_id)
            .create(&pool)
            .await;
    }

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get("/interesting?search%5Bterm%5D=flexbox")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(&format!("/{}#m{}", flexbox.message_id, flexbox.message_id)));
    assert!(!body.contains(&format!("/{}#m{}", grid.message_id, grid.message_id)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn search_pages_are_noindex(pool: PgPool) {
    readable_forum(&pool).await;
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/search?search%5Bterm%5D=css").send(&app.router).await;
    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(Some("noindex, follow"), robots(&response));
}
