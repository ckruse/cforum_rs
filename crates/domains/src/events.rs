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

use cf_core::CoreError;
use cf_core::time::{forum_tz, local};
use cf_core::validations::{self, FieldErrors};
use jiff::civil::{self, Date};
use jiff::tz::TimeZone;
use jiff_sqlx::DateTime;
use serde::Serialize;
use sqlx::{Connection, PgConnection, PgExecutor};

use crate::accounts::SessionUser;
use crate::auditing::{self, Act, Auditable};

mod admin;

#[cfg(test)]
mod tests;

pub use admin::{
    AdminEventColumn, AdminEventPage, EventData, create_event, delete_event, list_admin_events, update_event,
};

pub const PER_PAGE: i64 = 50;

const INPUT_FORMAT: &str = "%Y-%m-%dT%H:%M";
const ALREADY_ATTENDING: &str = "Sie sind für diesen Termin bereits angemeldet.";
const NAME_TAKEN: &str =
    "Dieser Name gehört zu einem registrierten Benutzer. Bitte melden Sie sich an oder wählen Sie einen anderen Namen.";
const INVALID_TIME: &str = "Bitte geben Sie die Zeit im Format JJJJ-MM-TT HH:MM an!";

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Event {
    pub event_id: i64,
    pub name: String,
    pub description: String,
    pub location: Option<String>,
    pub maps_link: Option<String>,
    pub start_date: jiff_sqlx::Date,
    pub end_date: jiff_sqlx::Date,
    pub visible: bool,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

impl Event {
    pub fn is_open(&self, today: Date) -> bool {
        self.visible && today <= self.end_date.to_jiff()
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Attendee {
    pub attendee_id: i64,
    pub event_id: i64,
    pub user_id: Option<i64>,
    pub name: String,
    pub comment: Option<String>,
    pub starts_at: Option<String>,
    pub planned_start: Option<DateTime>,
    pub planned_arrival: DateTime,
    pub planned_leave: Option<DateTime>,
    pub seats: Option<i32>,
}

impl Auditable for Attendee {
    const RELATION: &'static str = "attendees";

    fn audit_id(&self) -> i64 {
        self.attendee_id
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        auditing::to_json(self)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttendeeData {
    pub name: String,
    pub starts_at: String,
    pub seats: String,
    pub planned_start: String,
    pub planned_arrival: String,
    pub planned_leave: String,
    pub comment: String,
}

impl AttendeeData {
    pub fn from_attendee(attendee: &Attendee) -> Self {
        Self {
            name: attendee.name.clone(),
            starts_at: attendee.starts_at.clone().unwrap_or_default(),
            seats: attendee.seats.map(|seats| seats.to_string()).unwrap_or_default(),
            planned_start: attendee.planned_start.as_ref().map(input_value).unwrap_or_default(),
            planned_arrival: input_value(&attendee.planned_arrival),
            planned_leave: attendee.planned_leave.as_ref().map(input_value).unwrap_or_default(),
            comment: attendee.comment.clone().unwrap_or_default(),
        }
    }
}

pub fn input_value(value: &DateTime) -> String {
    local(value).strftime(INPUT_FORMAT).to_string()
}

pub fn parse_local_time(value: &str) -> Option<DateTime> {
    let value = value.trim();
    let civil = civil::DateTime::strptime(INPUT_FORMAT, value)
        .or_else(|_| civil::DateTime::strptime("%Y-%m-%d %H:%M", value))
        .ok()?;
    let zoned = civil.to_zoned_datetime(forum_tz()).ok()?;

    Some(zoned.with_time_zone(TimeZone::UTC).datetime().into())
}

pub async fn count_visible(db: impl PgExecutor<'_>) -> Result<i64, CoreError> {
    sqlx::query_scalar!(r#"SELECT COUNT(*) AS "count!" FROM events WHERE visible"#)
        .fetch_one(db)
        .await
        .map_err(CoreError::from)
}

pub async fn list_visible(limit: i64, offset: i64, db: impl PgExecutor<'_>) -> Result<Vec<Event>, CoreError> {
    sqlx::query_as!(
        Event,
        r#"
        SELECT event_id, name, description, location, maps_link, start_date, end_date, visible, latitude, longitude
        FROM events
        WHERE visible
        ORDER BY start_date DESC, event_id DESC
        LIMIT $1 OFFSET $2
        "#,
        limit,
        offset
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get_event(event_id: i64, db: impl PgExecutor<'_>) -> Result<Option<Event>, CoreError> {
    sqlx::query_as!(
        Event,
        r#"
        SELECT event_id, name, description, location, maps_link, start_date, end_date, visible, latitude, longitude
        FROM events
        WHERE event_id = $1
        "#,
        event_id
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn list_attendees(event_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<Attendee>, CoreError> {
    sqlx::query_as!(
        Attendee,
        r#"
        SELECT
            a.attendee_id, a.event_id, a.user_id, COALESCE(u.username, a.name) AS "name!", a.comment, a.starts_at,
            a.planned_start, a.planned_arrival, a.planned_leave, a.seats
        FROM attendees a
        LEFT JOIN users u USING (user_id)
        WHERE a.event_id = $1
        ORDER BY LOWER(COALESCE(u.username, a.name)), a.attendee_id
        "#,
        event_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get_attendee(
    event_id: i64,
    attendee_id: i64,
    db: impl PgExecutor<'_>,
) -> Result<Option<Attendee>, CoreError> {
    sqlx::query_as!(
        Attendee,
        r#"
        SELECT
            a.attendee_id, a.event_id, a.user_id, COALESCE(u.username, a.name) AS "name!", a.comment, a.starts_at,
            a.planned_start, a.planned_arrival, a.planned_leave, a.seats
        FROM attendees a
        LEFT JOIN users u USING (user_id)
        WHERE a.event_id = $1 AND a.attendee_id = $2
        "#,
        event_id,
        attendee_id
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn attends(event_id: i64, user_id: i64, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM attendees WHERE event_id = $1 AND user_id = $2) AS "attends!""#,
        event_id,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

struct ValidAttendee<'a> {
    starts_at: Option<&'a str>,
    seats: Option<i32>,
    planned_start: Option<DateTime>,
    planned_arrival: DateTime,
    planned_leave: Option<DateTime>,
    comment: Option<&'a str>,
}

fn non_empty(value: &str) -> Option<&str> {
    let value = value.trim();

    if value.is_empty() { None } else { Some(value) }
}

fn parse_time(errors: &mut FieldErrors, field: &str, value: &str) -> Option<DateTime> {
    let value = non_empty(value)?;
    let parsed = parse_local_time(value);

    if parsed.is_none() {
        errors.add(field, INVALID_TIME);
    }

    parsed
}

fn parse_seats(errors: &mut FieldErrors, value: &str) -> Option<i32> {
    let value = non_empty(value)?;

    match value.parse::<i32>() {
        Ok(seats) if seats >= 0 => Some(seats),

        _ => {
            errors.add("seats", "Bitte geben Sie eine ganze Zahl ab 0 an!");
            None
        }
    }
}

async fn name_taken(name: &str, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(r#"SELECT EXISTS(SELECT 1 FROM users WHERE LOWER(username) = LOWER($1)) AS "taken!""#, name)
        .fetch_one(db)
        .await
        .map_err(CoreError::from)
}

async fn validate_guest_name<'a>(
    errors: &mut FieldErrors,
    name: &'a str,
    unchanged: Option<&str>,
    db: &mut PgConnection,
) -> Result<&'a str, CoreError> {
    let name = name.trim();

    validations::required(errors, "name", Some(name), "Bitte geben Sie Ihren Namen an!");
    validations::max_length(errors, "name", Some(name), 250, "Der Name darf höchstens 250 Zeichen lang sein!");

    if !name.is_empty() && unchanged != Some(name) && name_taken(name, &mut *db).await? {
        errors.add("name", NAME_TAKEN);
    }

    Ok(name)
}

fn validate(data: &AttendeeData, mut errors: FieldErrors) -> Result<ValidAttendee<'_>, CoreError> {
    let starts_at = non_empty(&data.starts_at);
    let comment = non_empty(&data.comment);

    validations::max_length(
        &mut errors,
        "starts_at",
        starts_at,
        255,
        "Der Start-Ort darf höchstens 255 Zeichen lang sein!",
    );
    validations::max_length(
        &mut errors,
        "comment",
        comment,
        2000,
        "Der Kommentar darf höchstens 2000 Zeichen lang sein!",
    );
    validations::required(
        &mut errors,
        "planned_arrival",
        Some(data.planned_arrival.trim()),
        "Bitte geben Sie Ihre geplante Ankunft an!",
    );

    let seats = parse_seats(&mut errors, &data.seats);
    let planned_start = parse_time(&mut errors, "planned_start", &data.planned_start);
    let planned_arrival = parse_time(&mut errors, "planned_arrival", &data.planned_arrival);
    let planned_leave = parse_time(&mut errors, "planned_leave", &data.planned_leave);

    let (Some(planned_arrival), true) = (planned_arrival, errors.is_empty()) else {
        return Err(CoreError::Validation(errors));
    };

    Ok(ValidAttendee {
        starts_at,
        seats,
        planned_start,
        planned_arrival,
        planned_leave,
        comment,
    })
}

fn unique_violation(err: sqlx::Error) -> CoreError {
    let already_attending = err
        .as_database_error()
        .is_some_and(|db_err| db_err.constraint() == Some("attendees_event_id_user_id_key"));

    if !already_attending {
        return CoreError::from(err);
    }

    let mut errors = FieldErrors::new();
    errors.add("form", ALREADY_ATTENDING);

    CoreError::Validation(errors)
}

pub async fn create_attendee(
    event: &Event,
    user: Option<&SessionUser>,
    data: &AttendeeData,
    db: &mut PgConnection,
) -> Result<Attendee, CoreError> {
    let mut tx = db.begin().await?;
    let mut errors = FieldErrors::new();

    let name = match user {
        Some(user) => user.username.as_str(),
        None => validate_guest_name(&mut errors, &data.name, None, &mut tx).await?,
    };

    let valid = validate(data, errors)?;
    let user_id = user.map(|user| user.user_id);

    let attendee = sqlx::query_as!(
        Attendee,
        r#"
        INSERT INTO attendees (
            event_id, user_id, name, comment, starts_at, planned_start, planned_arrival, planned_leave, seats,
            created_at, updated_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING
            attendee_id, event_id, user_id, name, comment, starts_at, planned_start, planned_arrival, planned_leave,
            seats
        "#,
        event.event_id,
        user_id,
        name,
        valid.comment,
        valid.starts_at,
        valid.planned_start as Option<DateTime>,
        valid.planned_arrival as DateTime,
        valid.planned_leave as Option<DateTime>,
        valid.seats
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&attendee, Act::Create, user_id, &mut tx).await?;

    tx.commit().await?;

    Ok(attendee)
}

async fn lock_attendee(event_id: i64, attendee_id: i64, db: &mut PgConnection) -> Result<Option<Attendee>, CoreError> {
    sqlx::query_as!(
        Attendee,
        r#"
        SELECT
            attendee_id, event_id, user_id, name, comment, starts_at, planned_start, planned_arrival, planned_leave,
            seats
        FROM attendees
        WHERE event_id = $1 AND attendee_id = $2
        FOR UPDATE
        "#,
        event_id,
        attendee_id
    )
    .fetch_optional(&mut *db)
    .await
    .map_err(CoreError::from)
}

pub async fn update_attendee(
    event_id: i64,
    attendee_id: i64,
    data: &AttendeeData,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<Attendee>, CoreError> {
    let mut tx = db.begin().await?;

    let Some(existing) = lock_attendee(event_id, attendee_id, &mut tx).await? else {
        return Ok(None);
    };

    let mut errors = FieldErrors::new();

    let name = if existing.user_id.is_some() {
        existing.name.as_str()
    } else {
        validate_guest_name(&mut errors, &data.name, Some(&existing.name), &mut tx).await?
    };

    let valid = validate(data, errors)?;

    let attendee = sqlx::query_as!(
        Attendee,
        r#"
        UPDATE attendees
        SET
            name = $1, comment = $2, starts_at = $3, planned_start = $4, planned_arrival = $5, planned_leave = $6,
            seats = $7, updated_at = NOW() AT TIME ZONE 'utc'
        WHERE attendee_id = $8
        RETURNING
            attendee_id, event_id, user_id, name, comment, starts_at, planned_start, planned_arrival, planned_leave,
            seats
        "#,
        name,
        valid.comment,
        valid.starts_at,
        valid.planned_start as Option<DateTime>,
        valid.planned_arrival as DateTime,
        valid.planned_leave as Option<DateTime>,
        valid.seats,
        attendee_id
    )
    .fetch_one(&mut *tx)
    .await?;

    auditing::audit(&attendee, Act::Update, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Some(attendee))
}

pub async fn delete_attendee(
    event_id: i64,
    attendee_id: i64,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<Attendee>, CoreError> {
    let mut tx = db.begin().await?;

    let Some(attendee) = lock_attendee(event_id, attendee_id, &mut tx).await? else {
        return Ok(None);
    };

    auditing::audit(&attendee, Act::Destroy, Some(actor_id), &mut tx).await?;

    sqlx::query!("DELETE FROM attendees WHERE attendee_id = $1", attendee_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(Some(attendee))
}
