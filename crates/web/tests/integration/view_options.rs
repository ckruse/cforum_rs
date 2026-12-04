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
use cf_fixtures::{ForumBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn stores_view_options_in_readable_cookies(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/view-options")
        .form(&[
            ("readmode", "nested"),
            ("order", "ascending"),
            ("return_to", "http://localhost:4001/all"),
        ])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/all"), super::location(&response));

    let readmode = super::set_cookie(&response, "cf_readmode").expect("readmode cookie");
    assert_eq!("nested", readmode.value());
    assert_ne!(Some(true), readmode.http_only());
    assert_eq!(
        Some("ascending"),
        super::set_cookie(&response, "cf_order")
            .map(|c| c.value().to_owned())
            .as_deref()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn removes_cookies_for_the_default_and_ignores_unknown_values(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/view-options")
        .form(&[
            ("readmode", ""),
            ("order", "sideways"),
            ("return_to", "https://example.com/"),
        ])
        .cookie("cf_readmode=nested; cf_order=ascending")
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_ne!(Some("https://example.com/"), super::location(&response));
    assert!(super::is_removal(&super::set_cookie(&response, "cf_readmode").expect("removal")));
    assert!(super::set_cookie(&response, "cf_order").is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn view_query_no_longer_sets_cookies(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("views")
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/views")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let response = cf_fixtures::get(&format!("/views{}/{}?rm=nested", thread.slug, thread.message_id))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());
    assert!(super::set_cookie(&response, "cf_readmode").is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn watched_page_sends_users_to_their_subscriptions(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;

    let response = cf_fixtures::get("/watched")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/subscriptions"), super::location(&response));
}
