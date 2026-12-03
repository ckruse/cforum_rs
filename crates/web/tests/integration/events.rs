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

use axum::http::{StatusCode, header};
use cf_fixtures::{AttendeeBuilder, EventBuilder, UserBuilder};
use jiff::ToSpan;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const EVENT_ATTENDEE_FORM: &str = "cf_form_event_attendee";

async fn attendee_rows(pool: &PgPool, event_id: i64) -> Vec<(Option<i64>, String, String)> {
    sqlx::query_as(
        "SELECT user_id, name, planned_arrival::text FROM attendees WHERE event_id = $1 ORDER BY attendee_id",
    )
    .bind(event_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn audit_acts(pool: &PgPool) -> Vec<(String, Option<i64>)> {
    sqlx::query_as("SELECT act, user_id FROM auditing WHERE relation = 'attendees' ORDER BY auditing_id")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn hidden_events_are_only_listed_and_shown_to_admins(pool: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let visible = EventBuilder::new().name("Sommertreffen").create(&pool).await;
    let hidden = EventBuilder::new()
        .name("Geheimtreffen")
        .visible(false)
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let index = super::body_text(cf_fixtures::get("/events").send(&app.router).await).await;

    assert!(index.contains(&format!("href=\"http://localhost:4001/events/{}\"", visible.event_id)));
    assert!(!index.contains("Geheimtreffen"));

    let hidden_url = format!("/events/{}", hidden.event_id);
    let anonymous = cf_fixtures::get(&hidden_url).send(&app.router).await;

    assert_eq!(StatusCode::NOT_FOUND, anonymous.status());

    let session = super::logged_in_session(&app.store, &admin).await;
    let as_admin = cf_fixtures::get(&hidden_url)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, as_admin.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_page_allows_map_tiles_but_no_geocoder_in_csp(pool: PgPool) {
    let event = EventBuilder::new().location("Steinfurt").create(&pool).await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get(&format!("/events/{}", event.event_id))
        .send(&app.router)
        .await;
    let csp = response.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap();

    assert!(csp.contains("https://tile.openstreetmap.de"));
    assert!(!csp.contains("https://nominatim.openstreetmap.org"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_page_embeds_map_only_with_coordinates(pool: PgPool) {
    let located = EventBuilder::new()
        .location("Santa Fe")
        .maps_link("https://maps.example.org/santa-fe")
        .coordinates(-31.6333, -60.7)
        .create(&pool)
        .await;
    let unlocated = EventBuilder::new().location("Santa Fe").create(&pool).await;

    let app = App::new(pool).await;
    let located_page = super::body_text(
        cf_fixtures::get(&format!("/events/{}", located.event_id))
            .send(&app.router)
            .await,
    )
    .await;
    let unlocated_page = super::body_text(
        cf_fixtures::get(&format!("/events/{}", unlocated.event_id))
            .send(&app.router)
            .await,
    )
    .await;

    assert!(!located_page.contains("maps.example.org"));
    assert!(located_page.contains("data-event-map data-latitude=\"-31.6333\" data-longitude=\"-60.7\""));
    assert!(unlocated_page.contains("href=\"https://www.openstreetmap.org/search?query=Santa+Fe\""));
    assert!(!unlocated_page.contains("data-event-map"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn guest_signup_is_rejected_without_form_timer_or_with_honeypot(pool: PgPool) {
    let event = EventBuilder::new().create(&pool).await;

    let app = App::new(pool.clone()).await;
    let url = format!("/events/{}/attendees", event.event_id);
    let fields = [("name", "Gast"), ("planned_arrival", "2026-12-01T18:30")];

    let without_timer = cf_fixtures::post(&url).form(&fields).send(&app.router).await;

    assert_eq!(StatusCode::SEE_OTHER, without_timer.status());

    let honeypot = cf_fixtures::post(&url)
        .form(&[
            ("name", "Gast"),
            ("planned_arrival", "2026-12-01T18:30"),
            ("homepage", "spam"),
        ])
        .cookie(super::form_cookie(&app.state.config, EVENT_ATTENDEE_FORM, 10))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, honeypot.status());
    assert!(attendee_rows(&pool, event.event_id).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn guest_signs_up_with_local_time_stored_as_utc(pool: PgPool) {
    let event = EventBuilder::new().create(&pool).await;

    let app = App::new(pool.clone()).await;
    let response = cf_fixtures::post(&format!("/events/{}/attendees", event.event_id))
        .form(&[
            ("name", "Gast"),
            ("planned_arrival", "2026-12-01T18:30"),
            ("seats", "2"),
        ])
        .cookie(super::form_cookie(&app.state.config, EVENT_ATTENDEE_FORM, 10))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(format!("http://localhost:4001/events/{}", event.event_id).as_str()), super::location(&response));
    assert_eq!(
        vec![(None, "Gast".to_owned(), "2026-12-01 17:30:00".to_owned())],
        attendee_rows(&pool, event.event_id).await
    );
    assert_eq!(vec![("create".to_owned(), None)], audit_acts(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn guest_cannot_use_a_registered_username(pool: PgPool) {
    UserBuilder::new().username("Christian").create(&pool).await;
    let event = EventBuilder::new().create(&pool).await;

    let app = App::new(pool.clone()).await;
    let response = cf_fixtures::post(&format!("/events/{}/attendees", event.event_id))
        .form(&[("name", "christian"), ("planned_arrival", "2026-12-01T18:30")])
        .cookie(super::form_cookie(&app.state.config, EVENT_ATTENDEE_FORM, 10))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert!(attendee_rows(&pool, event.event_id).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn user_signs_up_once_under_their_username(pool: PgPool) {
    let user = UserBuilder::new().username("Christian").create(&pool).await;
    let event = EventBuilder::new().create(&pool).await;

    let app = App::new(pool.clone()).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let url = format!("/events/{}/attendees", event.event_id);

    let first = cf_fixtures::post(&url)
        .form(&[("name", "Jemand anderes"), ("planned_arrival", "2026-12-01T18:30")])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, first.status());

    let second = cf_fixtures::get(&format!("{url}/new"))
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, second.status());
    assert_eq!(
        vec![(Some(user.user_id), "Christian".to_owned(), "2026-12-01 17:30:00".to_owned())],
        attendee_rows(&pool, event.event_id).await
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn signup_closes_after_the_last_day(pool: PgPool) {
    let today = cf_core::time::today();
    let past = today.saturating_sub(3.days());
    let event = EventBuilder::new()
        .dates(past, today.saturating_sub(1.day()))
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get(&format!("/events/{}/attendees/new", event.event_id))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn only_admins_change_attendees_after_the_last_day(pool: PgPool) {
    let today = cf_core::time::today();
    let owner = UserBuilder::new().create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let event = EventBuilder::new()
        .dates(today.saturating_sub(3.days()), today.saturating_sub(1.day()))
        .create(&pool)
        .await;
    let attendee = AttendeeBuilder::new()
        .event_id(event.event_id)
        .user_id(owner.user_id)
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let url = format!("/events/{}/attendees/{}", event.event_id, attendee.attendee_id);
    let fields = [("planned_arrival", "2026-12-01T18:30")];

    let owner_session = super::logged_in_session(&app.store, &owner).await;
    let forbidden = cf_fixtures::post(&url)
        .form(&fields)
        .cookie(super::session_cookie(owner_session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::FORBIDDEN, forbidden.status());

    let admin_session = super::logged_in_session(&app.store, &admin).await;
    let updated = cf_fixtures::post(&url)
        .form(&fields)
        .cookie(super::session_cookie(admin_session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, updated.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn only_owner_and_admins_change_attendees(pool: PgPool) {
    let owner = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let event = EventBuilder::new().create(&pool).await;
    let other_event = EventBuilder::new().create(&pool).await;
    let attendee = AttendeeBuilder::new()
        .event_id(event.event_id)
        .user_id(owner.user_id)
        .create(&pool)
        .await;

    let app = App::new(pool.clone()).await;
    let url = format!("/events/{}/attendees/{}", event.event_id, attendee.attendee_id);
    let fields = [
        ("planned_arrival", "2026-12-01T18:30"),
        ("comment", "Bringe Kuchen mit"),
    ];

    let anonymous = cf_fixtures::post(&url).form(&fields).send(&app.router).await;
    assert_eq!(StatusCode::FORBIDDEN, anonymous.status());

    let other_session = super::logged_in_session(&app.store, &other).await;
    let forbidden = cf_fixtures::post(&url)
        .form(&fields)
        .cookie(super::session_cookie(other_session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::FORBIDDEN, forbidden.status());

    let admin_session = super::logged_in_session(&app.store, &admin).await;
    let wrong_event =
        cf_fixtures::get(&format!("/events/{}/attendees/{}/edit", other_event.event_id, attendee.attendee_id))
            .cookie(super::session_cookie(admin_session))
            .send(&app.router)
            .await;
    assert_eq!(StatusCode::NOT_FOUND, wrong_event.status());

    let owner_session = super::logged_in_session(&app.store, &owner).await;
    let updated = cf_fixtures::post(&url)
        .form(&fields)
        .cookie(super::session_cookie(owner_session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, updated.status());

    let deleted = cf_fixtures::post(&format!("{url}/delete"))
        .form(&[("confirmed", "1")])
        .cookie(super::session_cookie(admin_session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, deleted.status());

    assert!(attendee_rows(&pool, event.event_id).await.is_empty());
    assert_eq!(
        vec![
            ("update".to_owned(), Some(owner.user_id)),
            ("destroy".to_owned(), Some(admin.user_id))
        ],
        audit_acts(&pool).await
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_without_confirmation_shows_confirm_page(pool: PgPool) {
    let owner = UserBuilder::new().create(&pool).await;
    let event = EventBuilder::new().create(&pool).await;
    let attendee = AttendeeBuilder::new()
        .event_id(event.event_id)
        .user_id(owner.user_id)
        .create(&pool)
        .await;

    let app = App::new(pool.clone()).await;
    let session = super::logged_in_session(&app.store, &owner).await;
    let response = cf_fixtures::post(&format!("/events/{}/attendees/{}/delete", event.event_id, attendee.attendee_id))
        .form(&[])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());
    assert!(
        super::body_text(response)
            .await
            .contains("name=\"confirmed\" value=\"1\"")
    );
    assert_eq!(1, attendee_rows(&pool, event.event_id).await.len());
}
