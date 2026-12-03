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
use cf_domains::groups::PermissionType;
use cf_fixtures::{ForumBuilder, InvisibleThreadBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn lists_only_threads_hidden_by_the_user(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("hiding")
        .standard_permission(PermissionType::Read)
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;

    let hidden = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/hidden")
        .create(&pool)
        .await;
    let visible = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/visible")
        .create(&pool)
        .await;
    let hidden_by_other = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/hidden-by-other")
        .create(&pool)
        .await;

    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&hidden)
        .create(&pool)
        .await;
    InvisibleThreadBuilder::new()
        .user(&other)
        .thread(&hidden_by_other)
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get("/invisible")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains(&format!("id=\"t{}\"", hidden.thread_id)));
    assert!(!body.contains(&format!("id=\"t{}\"", visible.thread_id)));
    assert!(!body.contains(&format!("id=\"t{}\"", hidden_by_other.thread_id)));
    assert!(body.contains("/hiding/2024/nov/17/hidden/unhide"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn is_forbidden_for_anonymous_users(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/invisible").send(&app.router).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn hiding_answers_json_requests_without_flash(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("hiding")
        .standard_permission(PermissionType::Read)
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/hidden")
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;

    let response = cf_fixtures::post("/hiding/2024/nov/17/hidden/hide")
        .cookie(super::session_cookie(session))
        .header("accept", "application/json")
        .form(&[])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(None, super::flash(&app.store, &response).await);

    let body: serde_json::Value = serde_json::from_str(&super::body_text(response).await).unwrap();
    assert!(body["message"].is_string(), "missing message in {body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn hiding_archived_threads_is_forbidden(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("hiding")
        .standard_permission(PermissionType::Read)
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/archived")
        .archived(true)
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = super::post_as(&app, &user, "/hiding/2024/nov/17/archived/hide", &[]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    let hidden: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM invisible_threads")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(0, hidden);
}
