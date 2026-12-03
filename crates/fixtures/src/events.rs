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

use cf_domains::events::{Attendee, Event};
use jiff::ToSpan;
use jiff::civil::Date;
use sqlx::{Acquire, Postgres};

#[derive(Debug)]
pub struct EventBuilder {
    name: Option<String>,
    location: Option<String>,
    maps_link: Option<String>,
    coordinates: Option<(f64, f64)>,
    start_date: Date,
    end_date: Date,
    visible: bool,
}

impl Default for EventBuilder {
    fn default() -> Self {
        let today = cf_core::time::today();

        Self {
            name: None,
            location: None,
            maps_link: None,
            coordinates: None,
            start_date: today,
            end_date: today.saturating_add(2.days()),
            visible: true,
        }
    }
}

impl EventBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn name(mut self, name: &str) -> Self {
        self.name = Some(name.to_owned());
        self
    }

    pub fn location(mut self, location: &str) -> Self {
        self.location = Some(location.to_owned());
        self
    }

    pub fn maps_link(mut self, maps_link: &str) -> Self {
        self.maps_link = Some(maps_link.to_owned());
        self
    }

    pub fn coordinates(mut self, latitude: f64, longitude: f64) -> Self {
        self.coordinates = Some((latitude, longitude));
        self
    }

    pub fn dates(mut self, start_date: Date, end_date: Date) -> Self {
        self.start_date = start_date;
        self.end_date = end_date;
        self
    }

    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Event
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let id = super::next_id();
        let now = super::now();

        cf_query_builder::insert()
            .table("events")
            .set("name", self.name.unwrap_or_else(|| format!("event-{id}")))
            .and_then(|q| q.set("description", format!("description-{id}")))
            .and_then(|q| q.set("location", self.location))
            .and_then(|q| q.set("maps_link", self.maps_link))
            .and_then(|q| q.set("latitude", self.coordinates.map(|(latitude, _)| latitude)))
            .and_then(|q| q.set("longitude", self.coordinates.map(|(_, longitude)| longitude)))
            .and_then(|q| q.set("start_date", jiff_sqlx::Date::from(self.start_date)))
            .and_then(|q| q.set("end_date", jiff_sqlx::Date::from(self.end_date)))
            .and_then(|q| q.set("visible", self.visible))
            .and_then(|q| q.set("created_at", now))
            .and_then(|q| q.set("updated_at", now))
            .expect("failed to build event fixture")
            .returning(
                "event_id, name, description, location, maps_link, start_date, end_date, visible, latitude, longitude",
            )
            .into_query_as::<Event>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert event fixture")
    }
}

#[derive(Debug, Default)]
pub struct AttendeeBuilder {
    event_id: Option<i64>,
    user_id: Option<i64>,
    name: Option<String>,
}

impl AttendeeBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn event_id(mut self, event_id: i64) -> Self {
        self.event_id = Some(event_id);
        self
    }

    pub fn user_id(mut self, user_id: i64) -> Self {
        self.user_id = Some(user_id);
        self
    }

    pub fn name(mut self, name: &str) -> Self {
        self.name = Some(name.to_owned());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Attendee
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let id = super::next_id();
        let now = super::now();
        let event_id = self.event_id.expect("attendee fixture needs an event");

        cf_query_builder::insert()
            .table("attendees")
            .set("event_id", event_id)
            .and_then(|q| q.set("user_id", self.user_id))
            .and_then(|q| q.set("name", self.name.unwrap_or_else(|| format!("attendee-{id}"))))
            .and_then(|q| q.set("planned_arrival", now))
            .and_then(|q| q.set("created_at", now))
            .and_then(|q| q.set("updated_at", now))
            .expect("failed to build attendee fixture")
            .returning(
                "attendee_id, event_id, user_id, name, comment, starts_at, planned_start, planned_arrival, \
                 planned_leave, seats",
            )
            .into_query_as::<Attendee>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert attendee fixture")
    }
}
