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
use cf_fixtures::UserBuilder;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, admin, body_text, get_as};

const PAGES: [&str; 6] = [
    "/admin/database",
    "/admin/database/tables",
    "/admin/database/tables/users",
    "/admin/database/indexes",
    "/admin/database/queries",
    "/admin/database/activity",
];

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn database_pages_are_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    let response = get_as(&app, &user, "/admin/database").await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn database_pages_render_for_admins(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool).await;

    for page in PAGES {
        let response = get_as(&app, &admin, page).await;

        assert_eq!(StatusCode::OK, response.status(), "{page}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unknown_table_is_not_found(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool).await;

    let response = get_as(&app, &admin, "/admin/database/tables/does_not_exist").await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn missing_extensions_are_explained(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool).await;

    let queries = body_text(get_as(&app, &admin, "/admin/database/queries").await).await;
    let table = body_text(get_as(&app, &admin, "/admin/database/tables/users").await).await;

    assert!(queries.contains("pg_stat_statements ist nicht verfügbar"));
    assert!(table.contains("pgstattuple ist nicht installiert"));
}
