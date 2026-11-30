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
use axum::http::{Response, StatusCode};
use cf_domains::accounts::User;
use cf_fixtures::{AttendeeBuilder, EventBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

type EventRow = (String, String, Option<String>, String, String, bool);

async fn get(app: &App, user: &User, path: &str) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::get(path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn post(app: &App, user: &User, path: &str, form: &[(&str, &str)]) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::post(path)
        .form(form)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn admin(pool: &PgPool) -> User {
    UserBuilder::new().username("Chefin").admin(true).create(pool).await
}

async fn event_rows(pool: &PgPool) -> Vec<EventRow> {
    sqlx::query_as(
        "SELECT name, description, location, start_date::text, end_date::text, visible FROM events ORDER BY event_id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn audit_acts(pool: &PgPool) -> Vec<(String, Option<i64>)> {
    sqlx::query_as("SELECT act, user_id FROM auditing WHERE relation = 'events' ORDER BY auditing_id")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_events_are_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let event = EventBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let edit = format!("/admin/events/{}/edit", event.event_id);
    let delete = format!("/admin/events/{}/delete", event.event_id);

    for path in ["/admin/events", "/admin/events/new", edit.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, get(&app, &user, path).await.status(), "GET {path}");
    }

    for path in ["/admin/events", edit.as_str(), delete.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, post(&app, &user, path, &[]).await.status(), "POST {path}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_creates_event(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(
        &app,
        &admin,
        "/admin/events",
        &[
            ("name", "Sommertreffen"),
            ("start_date", "2027-06-04"),
            ("end_date", "2027-06-06"),
            ("visible", "false"),
            ("visible", "true"),
            ("description", "Wir treffen uns."),
            ("location", "Emden"),
            ("maps_link", ""),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        vec![(
            "Sommertreffen".to_owned(),
            "Wir treffen uns.".to_owned(),
            Some("Emden".to_owned()),
            "2027-06-04".to_owned(),
            "2027-06-06".to_owned(),
            true
        )],
        event_rows(&pool).await
    );
    assert_eq!(vec![("create".to_owned(), Some(admin.user_id))], audit_acts(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_create_rejects_invalid_input(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(
        &app,
        &admin,
        "/admin/events",
        &[
            ("name", ""),
            ("start_date", "2027-06-06"),
            ("end_date", "2027-06-04"),
            ("description", "Wir treffen uns."),
        ],
    )
    .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert!(event_rows(&pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_hides_event(pool: PgPool) {
    let admin = admin(&pool).await;
    let event = EventBuilder::new().name("Wintertreffen").create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(
        &app,
        &admin,
        &format!("/admin/events/{}/edit", event.event_id),
        &[
            ("name", "Wintertreffen"),
            ("start_date", "2027-01-08"),
            ("end_date", "2027-01-10"),
            ("visible", "false"),
            ("description", "Abgesagt."),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        vec![(
            "Wintertreffen".to_owned(),
            "Abgesagt.".to_owned(),
            None,
            "2027-01-08".to_owned(),
            "2027-01-10".to_owned(),
            false
        )],
        event_rows(&pool).await
    );
    assert_eq!(vec![("update".to_owned(), Some(admin.user_id))], audit_acts(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_deletes_event_with_attendees(pool: PgPool) {
    let admin = admin(&pool).await;
    let event = EventBuilder::new().create(&pool).await;
    AttendeeBuilder::new().event_id(event.event_id).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let url = format!("/admin/events/{}/delete", event.event_id);

    let deleted = post(&app, &admin, &url, &[("confirmed", "1")]).await;
    let attendees: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM attendees")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(StatusCode::SEE_OTHER, deleted.status());
    assert!(event_rows(&pool).await.is_empty());
    assert_eq!(0, attendees);
    assert_eq!(vec![("destroy".to_owned(), Some(admin.user_id))], audit_acts(&pool).await);
}
