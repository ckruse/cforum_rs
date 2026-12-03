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

use cf_domains::accounts::Author;
use cf_domains::events::{Attendee, Event};
use cf_domains::paths as domain_paths;
use cf_domains::policies::{ChangeAttendee, Policy};
use jiff::civil::Date;
use jiff_sqlx::DateTime;

use crate::helpers;
use crate::middlewares::context::Ctx;
use crate::views::message::markdown_config;

#[cfg(test)]
mod tests;

const OSM_SEARCH: &str = "https://www.openstreetmap.org/search?query=";
const OSM_MARKER_ZOOM: u8 = 16;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coordinates {
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug)]
pub struct TimeLabel {
    pub iso: String,
    pub text: String,
}

#[derive(Debug)]
pub struct EventRow {
    pub name: String,
    pub url: String,
    pub location: Option<String>,
    pub start: TimeLabel,
    pub end: TimeLabel,
}

#[derive(Debug)]
pub struct EventView {
    pub name: String,
    pub visible: bool,
    pub location: Option<String>,
    pub start: TimeLabel,
    pub end: Option<TimeLabel>,
    pub description: String,
    pub map_url: Option<String>,
    pub coordinates: Option<Coordinates>,
}

#[derive(Debug)]
pub struct AttendeeView {
    pub id: String,
    pub name: String,
    pub profile_url: Option<String>,
    pub avatar_url: Option<String>,
    pub starts_at: Option<String>,
    pub planned_start: Option<TimeLabel>,
    pub planned_arrival: TimeLabel,
    pub planned_leave: Option<TimeLabel>,
    pub seats: Option<i32>,
    pub comment: Option<String>,
    pub actions: Option<AttendeeActions>,
}

#[derive(Debug)]
pub struct AttendeeActions {
    pub edit_url: String,
    pub delete_url: String,
}

pub fn date_label(date: Date) -> TimeLabel {
    TimeLabel {
        iso: date.strftime("%Y-%m-%d").to_string(),
        text: date.strftime("%d.%m.%Y").to_string(),
    }
}

fn time_label(ctx: &Ctx, value: &DateTime) -> TimeLabel {
    TimeLabel {
        iso: helpers::iso_datetime(value),
        text: helpers::posting_date_post(ctx, value),
    }
}

pub fn event_row(ctx: &Ctx, event: Event) -> EventRow {
    EventRow {
        url: domain_paths::event_url(&ctx.config, event.event_id),
        start: date_label(event.start_date.to_jiff()),
        end: date_label(event.end_date.to_jiff()),
        name: event.name,
        location: event.location,
    }
}

pub fn coordinates(event: &Event) -> Option<Coordinates> {
    Some(Coordinates {
        latitude: event.latitude?,
        longitude: event.longitude?,
    })
}

pub fn legacy_map_link(event: &Event) -> Option<&str> {
    event
        .maps_link
        .as_deref()
        .map(str::trim)
        .filter(|link| link.starts_with("https://") || link.starts_with("http://"))
}

pub fn map_url(event: &Event) -> Option<String> {
    if let Some(Coordinates { latitude, longitude }) = coordinates(event) {
        return Some(format!(
            "https://www.openstreetmap.org/?mlat={latitude}&mlon={longitude}#map={OSM_MARKER_ZOOM}/{latitude}/{longitude}"
        ));
    }

    if let Some(link) = legacy_map_link(event) {
        return Some(link.to_owned());
    }

    let location = event.location.as_deref().map(str::trim).filter(|l| !l.is_empty())?;
    let query = url::form_urlencoded::byte_serialize(location.as_bytes()).collect::<String>();

    Some(format!("{OSM_SEARCH}{query}"))
}

pub fn event_view(ctx: &Ctx, event: Event) -> EventView {
    let mut config = markdown_config(ctx);
    config.header_start_index = 3;

    let description = cf_markdown::render(&event.description, &config, Some(&format!("e{}", event.event_id)), &[]);
    let start = event.start_date.to_jiff();
    let end = event.end_date.to_jiff();

    EventView {
        map_url: map_url(&event),
        coordinates: coordinates(&event),
        name: event.name,
        visible: event.visible,
        location: event.location.filter(|location| !location.trim().is_empty()),
        start: date_label(start),
        end: if end == start { None } else { Some(date_label(end)) },
        description,
    }
}

pub fn attendee_view(
    ctx: &Ctx,
    event: &Event,
    attendee: Attendee,
    author: Option<&Author>,
    today: Date,
) -> AttendeeView {
    let config = &ctx.config;
    let (event_id, attendee_id) = (attendee.event_id, attendee.attendee_id);

    let actions = if ChangeAttendee::new(ctx.actor(), event, &attendee, today).allowed() {
        Some(AttendeeActions {
            edit_url: domain_paths::edit_attendee_url(config, event_id, attendee_id),
            delete_url: domain_paths::delete_attendee_url(config, event_id, attendee_id),
        })
    } else {
        None
    };

    AttendeeView {
        id: format!("attendee-{attendee_id}"),
        profile_url: attendee.user_id.map(|user_id| domain_paths::user_url(config, user_id)),
        avatar_url: domain_paths::avatar_url(config, author),
        planned_start: attendee.planned_start.as_ref().map(|value| time_label(ctx, value)),
        planned_arrival: time_label(ctx, &attendee.planned_arrival),
        planned_leave: attendee.planned_leave.as_ref().map(|value| time_label(ctx, value)),
        actions,
        name: attendee.name,
        starts_at: attendee.starts_at.filter(|starts_at| !starts_at.trim().is_empty()),
        seats: attendee.seats,
        comment: attendee.comment.filter(|comment| !comment.trim().is_empty()),
    }
}

pub fn attendee_count(count: usize) -> String {
    match count {
        0 => "keine Teilnehmer".to_owned(),
        1 => "ein Teilnehmer".to_owned(),
        n => format!("{n} Teilnehmer"),
    }
}
