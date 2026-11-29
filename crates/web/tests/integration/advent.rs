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
use cf_fixtures::AdventDayBuilder;
use jiff::civil::date;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_links_years(pool: PgPool) {
    AdventDayBuilder::new().date(date(2019, 12, 1)).create(&pool).await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get("/advent").send(&app.router).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("<a href=\"http://localhost:4001/advent/2019\">Adventskalender 2019</a>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_reveals_past_days_only(pool: PgPool) {
    let year = cf_core::time::today().year();

    AdventDayBuilder::new()
        .date(date(year - 1, 12, 5))
        .subject("Vergangener Tag")
        .create(&pool)
        .await;
    AdventDayBuilder::new()
        .date(date(year + 1, 12, 5))
        .subject("Zukünftiger Tag")
        .create(&pool)
        .await;

    let app = App::new(pool).await;

    let past = cf_fixtures::get(&format!("/advent/{}", year - 1))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, past.status());
    assert!(super::body_text(past).await.contains("Vergangener Tag"));

    let future = cf_fixtures::get(&format!("/advent/{}", year + 1))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, future.status());

    let body = super::body_text(future).await;

    assert!(!body.contains("Zukünftiger Tag"));
    assert!(body.contains("Dieses Türchen öffnet sich am 5. Dezember."));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_is_not_found_for_unknown_or_invalid_year(pool: PgPool) {
    let app = App::new(pool).await;

    for uri in ["/advent/2019", "/advent/abc", "/advent/0"] {
        let response = cf_fixtures::get(uri).send(&app.router).await;
        assert_eq!(StatusCode::NOT_FOUND, response.status(), "{uri}");
    }
}
