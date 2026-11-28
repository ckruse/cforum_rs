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
use cf_domains::badges::Badge;
use cf_fixtures::{BadgeBuilder, BadgeUserBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

async fn badge_with_holders(pool: &PgPool) -> Badge {
    let badge = BadgeBuilder::new()
        .name("Schreiberling")
        .slug("schreiberling")
        .create(pool)
        .await;
    let twice = UserBuilder::new().username("Zweimal").create(pool).await;
    let inactive = UserBuilder::new().username("Inaktiv").create(pool).await;

    BadgeUserBuilder::new().badge(&badge).user(&twice).create(pool).await;
    BadgeUserBuilder::new().badge(&badge).user(&twice).create(pool).await;
    BadgeUserBuilder::new()
        .badge(&badge)
        .user(&inactive)
        .active(false)
        .create(pool)
        .await;

    badge
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_counts_active_holders_once(pool: PgPool) {
    badge_with_holders(&pool).await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get("/badges").send(&app.router).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("<a href=\"http://localhost:4001/badges/schreiberling\">Schreiberling</a>"));
    assert!(body.contains("Anzahl Benutzer: </span>1</td>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_lists_active_holders(pool: PgPool) {
    badge_with_holders(&pool).await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get("/badges/schreiberling").send(&app.router).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("alt=\"\" width=\"20\" height=\"20\" loading=\"lazy\"> Zweimal</a> × 2"));
    assert!(!body.contains("Inaktiv"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_is_not_found_for_unknown_slug(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/badges/unknown").send(&app.router).await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}
