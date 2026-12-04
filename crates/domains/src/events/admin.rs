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
use cf_core::validations::{self, FieldErrors};
use cf_query_builder::{self as sql, SelectStatement};
use jiff::civil::Date;
use serde::Deserialize;
use sqlx::{Connection, PgConnection};

use super::Event;
use crate::auditing::{self, Act, Auditable};
use crate::pagination::checked_page_count;

const NAME_TAKEN: &str = "Es gibt bereits einen Termin mit diesem Namen!";
const MAX_LENGTH: usize = 255;
const COORDINATES_INCOMPLETE: &str = "Bitte geben Sie Breiten- und Längengrad an!";

impl Auditable for Event {
    const RELATION: &'static str = "events";

    fn audit_id(&self) -> i64 {
        self.event_id
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        auditing::to_json(self)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventData {
    pub name: String,
    pub description: String,
    pub location: String,
    pub remove_maps_link: bool,
    pub latitude: String,
    pub longitude: String,
    pub start_date: String,
    pub end_date: String,
    pub visible: bool,
}

impl EventData {
    pub fn from_event(event: &Event) -> Self {
        Self {
            name: event.name.clone(),
            description: event.description.clone(),
            location: event.location.clone().unwrap_or_default(),
            remove_maps_link: false,
            latitude: event.latitude.map(|value| value.to_string()).unwrap_or_default(),
            longitude: event.longitude.map(|value| value.to_string()).unwrap_or_default(),
            start_date: event.start_date.to_jiff().to_string(),
            end_date: event.end_date.to_jiff().to_string(),
            visible: event.visible,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdminEventColumn {
    Name,
    Location,
    #[default]
    StartDate,
    EndDate,
    Visible,
}

impl AdminEventColumn {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Location => "location",
            Self::StartDate => "start_date",
            Self::EndDate => "end_date",
            Self::Visible => "visible",
        }
    }

    fn order_expr(&self) -> &'static str {
        match self {
            Self::Name => "LOWER(name)",
            Self::Location => "LOWER(location)",
            Self::StartDate => "start_date",
            Self::EndDate => "end_date",
            Self::Visible => "visible",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AdminEventPage {
    pub events: Vec<Event>,
    pub total: i64,
    pub pages: i64,
}

fn admin_events_query(term: Option<&str>) -> Result<SelectStatement, CoreError> {
    let query = sql::select().from("events");

    let Some(term) = term else {
        return Ok(query);
    };

    let pattern = format!("%{}%", sql::escape_like(term));

    Ok(query.and_where_with_args(
        "LOWER(name) LIKE LOWER($n) ESCAPE '\\' OR LOWER(location) LIKE LOWER($n) ESCAPE '\\'",
        vec![pattern.clone(), pattern],
    )?)
}

pub async fn list_admin_events(
    term: Option<&str>,
    column: AdminEventColumn,
    descending: bool,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<AdminEventPage>, CoreError> {
    let total: i64 = admin_events_query(term)?
        .select("COUNT(*)")
        .into_query_scalar()
        .fetch_one(&mut *db)
        .await?;

    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let direction = if descending { "DESC" } else { "ASC" };

    let events = admin_events_query(term)?
        .select("event_id, name, description, location, maps_link, start_date, end_date, visible, latitude, longitude")
        .order_by(sql::assert_sql_safe(format!("{} {direction} NULLS LAST", column.order_expr())))
        .order_by("event_id DESC")
        .limit(per_page)
        .offset((page - 1) * per_page)
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    Ok(Some(AdminEventPage { events, total, pages }))
}

struct ValidEvent<'a> {
    name: &'a str,
    description: &'a str,
    location: Option<&'a str>,
    remove_maps_link: bool,
    latitude: Option<f64>,
    longitude: Option<f64>,
    start_date: Date,
    end_date: Date,
    visible: bool,
}

fn parse_date(errors: &mut FieldErrors, field: &str, value: &str) -> Option<Date> {
    if value.is_empty() {
        errors.add(field, "Bitte geben Sie ein Datum an!");
        return None;
    }

    let Ok(date) = value.parse::<Date>() else {
        errors.add(field, "Bitte geben Sie ein gültiges Datum im Format JJJJ-MM-TT an!");
        return None;
    };

    Some(date)
}

fn parse_coordinate(errors: &mut FieldErrors, field: &str, value: &str, limit: f64, message: &str) -> Option<f64> {
    let Ok(number) = value.replace(',', ".").parse::<f64>() else {
        errors.add(field, "Bitte geben Sie eine Zahl an!");
        return None;
    };

    if !number.is_finite() || number.abs() > limit {
        errors.add(field, message);
        return None;
    }

    Some(number)
}

fn parse_coordinates(errors: &mut FieldErrors, latitude: &str, longitude: &str) -> (Option<f64>, Option<f64>) {
    match (latitude.is_empty(), longitude.is_empty()) {
        (true, true) => (None, None),
        (true, false) => {
            errors.add("latitude", COORDINATES_INCOMPLETE);
            (None, None)
        }

        (false, true) => {
            errors.add("longitude", COORDINATES_INCOMPLETE);
            (None, None)
        }

        (false, false) => (
            parse_coordinate(errors, "latitude", latitude, 90.0, "Der Breitengrad muss zwischen -90 und 90 liegen!"),
            parse_coordinate(
                errors,
                "longitude",
                longitude,
                180.0,
                "Der Längengrad muss zwischen -180 und 180 liegen!",
            ),
        ),
    }
}

fn optional(value: &str) -> Option<&str> {
    if value.is_empty() { None } else { Some(value) }
}

fn validate(data: &EventData) -> Result<ValidEvent<'_>, CoreError> {
    let mut errors = FieldErrors::new();
    let name = data.name.trim();
    let description = data.description.trim();
    let location = optional(data.location.trim());

    validations::required(&mut errors, "name", Some(name), "Bitte geben Sie einen Namen an!");
    validations::max_length(
        &mut errors,
        "name",
        Some(name),
        MAX_LENGTH,
        "Der Name darf höchstens 255 Zeichen lang sein!",
    );
    validations::required(&mut errors, "description", Some(description), "Bitte geben Sie eine Beschreibung an!");
    validations::max_length(
        &mut errors,
        "location",
        location,
        MAX_LENGTH,
        "Der Ort darf höchstens 255 Zeichen lang sein!",
    );

    let (latitude, longitude) = parse_coordinates(&mut errors, data.latitude.trim(), data.longitude.trim());
    let start_date = parse_date(&mut errors, "start_date", data.start_date.trim());
    let end_date = parse_date(&mut errors, "end_date", data.end_date.trim());

    if let (Some(start_date), Some(end_date)) = (start_date, end_date)
        && end_date < start_date
    {
        errors.add("end_date", "Das End-Datum darf nicht vor dem Start-Datum liegen!");
    }

    let (Some(start_date), Some(end_date), true) = (start_date, end_date, errors.is_empty()) else {
        return Err(CoreError::Validation(errors));
    };

    Ok(ValidEvent {
        name,
        description,
        location,
        remove_maps_link: data.remove_maps_link,
        latitude,
        longitude,
        start_date,
        end_date,
        visible: data.visible,
    })
}

fn unique_violation(err: sqlx::Error) -> CoreError {
    let taken = err
        .as_database_error()
        .and_then(|db_err| db_err.constraint())
        .is_some_and(|constraint| constraint == "events_lower_idx");

    if !taken {
        return CoreError::from(err);
    }

    let mut errors = FieldErrors::new();
    errors.add("name", NAME_TAKEN);

    CoreError::Validation(errors)
}

pub async fn create_event(data: &EventData, actor_id: i64, db: &mut PgConnection) -> Result<Event, CoreError> {
    let valid = validate(data)?;
    let mut tx = db.begin().await?;

    let event = sqlx::query_as!(
        Event,
        r#"
        INSERT INTO events (name, description, location, start_date, end_date, visible, latitude, longitude,
                            created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING event_id, name, description, location, maps_link, start_date, end_date, visible, latitude, longitude
        "#,
        valid.name,
        valid.description,
        valid.location,
        jiff_sqlx::Date::from(valid.start_date),
        jiff_sqlx::Date::from(valid.end_date),
        valid.visible,
        valid.latitude,
        valid.longitude
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&event, Act::Create, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(event)
}

pub async fn update_event(
    event_id: i64,
    data: &EventData,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<Event>, CoreError> {
    let valid = validate(data)?;
    let mut tx = db.begin().await?;

    let exists = sqlx::query_scalar!("SELECT event_id FROM events WHERE event_id = $1 FOR UPDATE", event_id)
        .fetch_optional(&mut *tx)
        .await?;

    if exists.is_none() {
        return Ok(None);
    }

    let event = sqlx::query_as!(
        Event,
        r#"
        UPDATE events
        SET name = $1, description = $2, location = $3,
            maps_link = CASE WHEN $4 THEN NULL ELSE maps_link END,
            start_date = $5, end_date = $6, visible = $7, latitude = $8, longitude = $9,
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE event_id = $10
        RETURNING event_id, name, description, location, maps_link, start_date, end_date, visible, latitude, longitude
        "#,
        valid.name,
        valid.description,
        valid.location,
        valid.remove_maps_link,
        jiff_sqlx::Date::from(valid.start_date),
        jiff_sqlx::Date::from(valid.end_date),
        valid.visible,
        valid.latitude,
        valid.longitude,
        event_id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&event, Act::Update, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Some(event))
}

pub async fn delete_event(event_id: i64, actor_id: i64, db: &mut PgConnection) -> Result<Option<Event>, CoreError> {
    let mut tx = db.begin().await?;

    let event = sqlx::query_as!(
        Event,
        r#"
        DELETE FROM events
        WHERE event_id = $1
        RETURNING event_id, name, description, location, maps_link, start_date, end_date, visible, latitude, longitude
        "#,
        event_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(event) = event else {
        return Ok(None);
    };

    auditing::audit(&event, Act::Destroy, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Some(event))
}
