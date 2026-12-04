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
use cf_domains::groups::AccessLevel;
use cf_fixtures::{ForumBuilder, InterestingMessageBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn lists_only_messages_marked_by_the_user(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("marking")
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;

    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/marked")
        .create(&pool)
        .await;
    let unmarked = MessageBuilder::new()
        .thread(&thread)
        .subject("nicht markiert")
        .create(&pool)
        .await;
    let marked_by_other = MessageBuilder::new()
        .thread(&thread)
        .subject("von anderen markiert")
        .create(&pool)
        .await;

    InterestingMessageBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&pool)
        .await;
    InterestingMessageBuilder::new()
        .user(&other)
        .message(&marked_by_other)
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get("/interesting")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    let base = "http://localhost:4001/marking/2023/nov/17/marked";

    assert!(body.contains(&format!("action=\"{base}/{}/boring\"", thread.message_id)));
    assert!(!body.contains(&format!("{base}/{}", unmarked.message_id)));
    assert!(!body.contains(&format!("{base}/{}", marked_by_other.message_id)));
    assert!(body.contains("<input type=\"hidden\" name=\"return_to\" value=\"http://localhost:4001/interesting\">"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn is_forbidden_for_anonymous_users(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/interesting").send(&app.router).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}
