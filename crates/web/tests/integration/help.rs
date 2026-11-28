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
use cf_domains::badges::BadgeType;
use cf_domains::groups::PermissionType;
use cf_fixtures::{
    BadgeBuilder, BadgeGroupBuilder, BadgeUserBuilder, GroupBuilder, GroupUserBuilder, PermissionBuilder, UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn lists_moderators(pool: PgPool) {
    UserBuilder::new().username("Chefin").admin(true).create(&pool).await;
    UserBuilder::new().username("Normalo").create(&pool).await;

    let tools = BadgeBuilder::new()
        .badge_type(BadgeType::ModeratorTools)
        .create(&pool)
        .await;
    let badged = UserBuilder::new().username("Medaillenmod").create(&pool).await;
    let retired = UserBuilder::new().username("Ehemalig").create(&pool).await;
    BadgeUserBuilder::new().badge(&tools).user(&badged).create(&pool).await;
    BadgeUserBuilder::new()
        .badge(&tools)
        .user(&retired)
        .active(false)
        .create(&pool)
        .await;

    let grouped = UserBuilder::new().username("Gruppenmod").create(&pool).await;
    let group = GroupBuilder::new().create(&pool).await;
    GroupUserBuilder::new().group(&group).user(&grouped).create(&pool).await;
    PermissionBuilder::new()
        .group(&group)
        .permission(PermissionType::Moderate)
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get("/help").send(&app.router).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("Zur Zeit gibt es 3 Moderatoren:"));
    assert!(body.contains("> Chefin</a>"));
    assert!(body.contains("> Gruppenmod</a>"));
    assert!(body.contains("> Medaillenmod</a>"));
    assert!(!body.contains("Normalo"));
    assert!(!body.contains("Ehemalig"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn lists_badge_groups(pool: PgPool) {
    let badge = BadgeBuilder::new()
        .name("Schreiberling")
        .slug("schreiberling")
        .create(&pool)
        .await;

    BadgeGroupBuilder::new()
        .name("Schreibrechte")
        .badge(&badge)
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get("/help").send(&app.router).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(">Schreibrechte</h4>"));
    assert!(body.contains("<a href=\"http://localhost:4001/badges/schreiberling\">Schreiberling</a>"));
}
