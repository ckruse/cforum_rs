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
use cf_domains::advent;
use cf_fixtures::{AdventDayBuilder, UserBuilder};
use jiff::civil::date;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_advent_is_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let day = AdventDayBuilder::new().date(date(2026, 12, 1)).create(&pool).await;
    let app = App::new(pool).await;
    let edit = format!("/admin/advent-calendars/2026/{}/edit", day.id);
    let delete = format!("/admin/advent-calendars/2026/{}/delete", day.id);

    for path in [
        "/admin/advent-calendars",
        "/admin/advent-calendars/new",
        "/admin/advent-calendars/2026",
        edit.as_str(),
    ] {
        assert_eq!(StatusCode::FORBIDDEN, super::get_as(&app, &user, path).await.status(), "GET {path}");
    }

    for path in ["/admin/advent-calendars", edit.as_str(), delete.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, super::post_as(&app, &user, path, &[]).await.status(), "POST {path}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_year_page_shows_days_and_empty_slots(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let day = AdventDayBuilder::new()
        .date(date(2026, 12, 2))
        .subject("Zweites Türchen")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = super::body_text(super::get_as(&app, &admin, "/admin/advent-calendars").await).await;

    assert!(body.contains(r#"<a href="http://localhost:4001/admin/advent-calendars/2026">Adventskalender 2026</a>"#));

    let body = super::body_text(super::get_as(&app, &admin, "/admin/advent-calendars/2026").await).await;

    assert!(body.contains("Zweites Türchen"));
    assert!(body.contains(&format!(r#"href="http://localhost:4001/admin/advent-calendars/2026/{}/edit""#, day.id)));
    assert!(body.contains(r#"href="http://localhost:4001/admin/advent-calendars/new?date=2026-12-01""#));
    assert!(body.contains("Leider ist dieses Türchen leer"));
    assert!(!body.contains("data-advent-calendar"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_creates_day(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let form = super::body_text(super::get_as(&app, &admin, "/admin/advent-calendars/new?date=2026-12-04").await).await;

    assert!(form.contains(r#"value="2026-12-04""#));

    let response = super::post_as(
        &app,
        &admin,
        "/admin/advent-calendars",
        &[
            ("date", "2026-12-04"),
            ("user", "Chefin"),
            ("author", ""),
            ("subject", "Viertes Türchen"),
            ("link", ""),
            ("content", "Hallo *Welt*"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/advent-calendars/2026"), super::location(&response));

    let days = advent::list_days(2026, &pool).await.unwrap();

    assert_eq!(1, days.len());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_create_rejects_invalid_input(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let app = App::new(pool).await;

    let response = super::post_as(
        &app,
        &admin,
        "/admin/advent-calendars",
        &[
            ("date", "2026-11-30"),
            ("author", "Jemand"),
            ("subject", "Zu früh"),
            ("content", "x"),
        ],
    )
    .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("<title>Fehler: Neuer Adventskalender-Tag"));
    assert!(body.contains(r##"<a href="#advent_day_date">Datum</a>"##));
    assert!(body.contains(r#"value="Zu früh""#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_deletes_day_after_confirmation(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let day = AdventDayBuilder::new().date(date(2026, 12, 6)).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/advent-calendars/2026/{}/delete", day.id);

    let response = super::post_as(&app, &admin, &path, &[]).await;

    assert_eq!(StatusCode::OK, response.status());
    assert!(advent::get_day(day.id, &pool).await.unwrap().is_some());

    let response = super::post_as(&app, &admin, &path, &[("confirmed", "1")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert!(advent::get_day(day.id, &pool).await.unwrap().is_none());
}
