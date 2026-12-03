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
use axum::http::{Response, StatusCode, header};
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

async fn coordinates(pool: &PgPool) -> Vec<(Option<f64>, Option<f64>)> {
    sqlx::query_as("SELECT latitude, longitude FROM events ORDER BY event_id")
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn maps_links(pool: &PgPool) -> Vec<Option<String>> {
    sqlx::query_scalar("SELECT maps_link FROM events ORDER BY event_id")
        .fetch_all(pool)
        .await
        .unwrap()
}

fn event_form<'a>(latitude: &'a str, longitude: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("name", "Releaseparty"),
        ("start_date", "2027-06-04"),
        ("end_date", "2027-06-04"),
        ("description", "Wir feiern."),
        ("location", "Santa Fe"),
        ("latitude", latitude),
        ("longitude", longitude),
    ]
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_form_allows_geocoder_in_csp(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool).await;

    let response = get(&app, &admin, "/admin/events/new").await;
    let csp = response.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap()
        .to_owned();

    assert_eq!(StatusCode::OK, response.status());
    assert!(csp.contains("https://nominatim.openstreetmap.org"));
    assert!(super::body_text(response).await.contains("data-event-geocoder"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_stores_coordinates_with_decimal_comma(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &admin, "/admin/events", &event_form("-31,6333", " -60.7 ")).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(vec![(Some(-31.6333), Some(-60.7))], coordinates(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_clears_coordinates(pool: PgPool) {
    let admin = admin(&pool).await;
    let event = EventBuilder::new().coordinates(52.1, 7.3).create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &admin, &format!("/admin/events/{}/edit", event.event_id), &event_form("", "")).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(vec![(None, None)], coordinates(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_rejects_incomplete_or_invalid_coordinates(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool.clone()).await;

    for (latitude, longitude, message) in [
        ("52.1", "", "Bitte geben Sie Breiten- und Längengrad an!"),
        ("", "7.3", "Bitte geben Sie Breiten- und Längengrad an!"),
        ("91", "7.3", "Der Breitengrad muss zwischen -90 und 90 liegen!"),
        ("52.1", "-180.5", "Der Längengrad muss zwischen -180 und 180 liegen!"),
        ("Santa Fe", "7.3", "Bitte geben Sie eine Zahl an!"),
        ("NaN", "7.3", "Der Breitengrad muss zwischen -90 und 90 liegen!"),
    ] {
        let response = post(&app, &admin, "/admin/events", &event_form(latitude, longitude)).await;

        assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status(), "{latitude}/{longitude}");
        assert!(super::body_text(response).await.contains(message), "{latitude}/{longitude}");
    }

    assert!(event_rows(&pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_update_keeps_legacy_maps_link(pool: PgPool) {
    let admin = admin(&pool).await;
    let event = EventBuilder::new()
        .maps_link("https://maps.example.org/santa-fe")
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &admin, &format!("/admin/events/{}/edit", event.event_id), &event_form("", "")).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(vec![Some("https://maps.example.org/santa-fe".to_owned())], maps_links(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_update_removes_legacy_maps_link(pool: PgPool) {
    let admin = admin(&pool).await;
    let event = EventBuilder::new()
        .maps_link("https://maps.example.org/santa-fe")
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;
    let mut form = event_form("", "");
    form.extend([("remove_maps_link", "false"), ("remove_maps_link", "true")]);

    let response = post(&app, &admin, &format!("/admin/events/{}/edit", event.event_id), &form).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(vec![None], maps_links(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_form_shows_legacy_maps_link(pool: PgPool) {
    let admin = admin(&pool).await;
    let linked = EventBuilder::new()
        .maps_link("https://maps.example.org/santa-fe")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let linked_form =
        super::body_text(get(&app, &admin, &format!("/admin/events/{}/edit", linked.event_id)).await).await;

    assert!(linked_form.contains("href=\"https://maps.example.org/santa-fe\""));
    assert!(linked_form.contains("name=\"remove_maps_link\""));
}
