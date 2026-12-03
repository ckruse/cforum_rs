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
use jiff::civil::Date;
use sqlx::{Connection, PgConnection, PgExecutor};

use super::{DAYS, Day};
use crate::accounts;
use crate::auditing::{self, Act, Auditable};
use crate::effects::Effects;
use crate::page_cache::Site;

const DATE_TAKEN: &str = "Für dieses Datum gibt es bereits einen Eintrag!";
const MAX_LENGTH: usize = 255;

impl Auditable for Day {
    const RELATION: &'static str = "advent_calendar_days";

    fn audit_id(&self) -> i64 {
        self.id
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        Ok(serde_json::json!({
            "id": self.id,
            "date": self.date.to_jiff().to_string(),
            "subject": self.subject,
            "author": self.author,
            "user_id": self.user_id,
            "link": self.link,
            "content": self.content,
        }))
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DayRecord {
    pub id: i64,
    pub date: jiff_sqlx::Date,
    pub subject: String,
    pub author: String,
    pub user_id: Option<i64>,
    pub link: Option<String>,
    pub content: Option<String>,
    pub username: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DayData {
    pub date: String,
    pub user: String,
    pub author: String,
    pub subject: String,
    pub link: String,
    pub content: String,
}

impl DayData {
    pub fn from_record(day: &DayRecord) -> Self {
        Self {
            date: day.date.to_jiff().to_string(),
            user: day.username.clone().unwrap_or_default(),
            author: day.author.clone(),
            subject: day.subject.clone(),
            link: day.link.clone().unwrap_or_default(),
            content: day.content.clone().unwrap_or_default(),
        }
    }
}

pub async fn get_day(id: i64, db: impl PgExecutor<'_>) -> Result<Option<DayRecord>, CoreError> {
    sqlx::query_as!(
        DayRecord,
        r#"
        SELECT d.id, d.date, d.subject, d.author, d.user_id, d.link, d.content, u.username AS "username?"
        FROM advent_calendar_days d
        LEFT JOIN users u USING (user_id)
        WHERE d.id = $1
        "#,
        id
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

struct ValidDay<'a> {
    date: Date,
    user_id: Option<i64>,
    author: String,
    subject: &'a str,
    link: Option<&'a str>,
    content: &'a str,
}

async fn date_taken(date: Date, except: Option<i64>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM advent_calendar_days WHERE date = $1 AND id IS DISTINCT FROM $2
        ) AS "taken!"
        "#,
        jiff_sqlx::Date::from(date),
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

fn parse_date(errors: &mut FieldErrors, date: &str) -> Option<Date> {
    if date.is_empty() {
        errors.add("date", "Bitte geben Sie ein Datum an!");
        return None;
    }

    let Ok(date) = date.parse::<Date>() else {
        errors.add("date", "Bitte geben Sie ein gültiges Datum an!");
        return None;
    };

    if date.month() != 12 || date.day() > DAYS {
        errors.add("date", "Das Datum muss zwischen dem 1. und dem 24. Dezember liegen!");
        return None;
    }

    Some(date)
}

async fn validate<'a>(
    data: &'a DayData,
    except: Option<i64>,
    db: &mut PgConnection,
) -> Result<ValidDay<'a>, CoreError> {
    let mut errors = FieldErrors::new();
    let username = data.user.trim();
    let subject = data.subject.trim();
    let link = data.link.trim();
    let content = data.content.trim();

    let date = parse_date(&mut errors, data.date.trim());

    if let Some(date) = date
        && date_taken(date, except, &mut *db).await?
    {
        errors.add("date", DATE_TAKEN);
    }

    let user = if username.is_empty() {
        None
    } else {
        let user = accounts::get_active_user_by_username(username, &mut *db).await?;

        if user.is_none() {
            errors.add("user", "Diesen Benutzer gibt es nicht!");
        }

        user
    };

    let author = match &user {
        Some(user) => user.username.clone(),
        None => data.author.trim().to_owned(),
    };

    if user.is_none() && username.is_empty() {
        validations::required(&mut errors, "author", Some(&author), "Bitte geben Sie einen Autor an!");
    }

    validations::max_length(
        &mut errors,
        "author",
        Some(&author),
        MAX_LENGTH,
        "Der Autor darf höchstens 255 Zeichen lang sein!",
    );

    validations::required(&mut errors, "subject", Some(subject), "Bitte geben Sie einen Betreff an!");
    validations::max_length(
        &mut errors,
        "subject",
        Some(subject),
        MAX_LENGTH,
        "Der Betreff darf höchstens 255 Zeichen lang sein!",
    );

    validations::url_format(
        &mut errors,
        "link",
        Some(link),
        "Der Link muss eine http(s)-Adresse sein!",
        "Bitte geben Sie einen gültigen Link an!",
    );
    validations::max_length(
        &mut errors,
        "link",
        Some(link),
        MAX_LENGTH,
        "Der Link darf höchstens 255 Zeichen lang sein!",
    );

    validations::required(&mut errors, "content", Some(content), "Bitte geben Sie einen Inhalt an!");

    errors.into_result()?;

    let Some(date) = date else {
        return Err(CoreError::Validation(FieldErrors::new()));
    };

    Ok(ValidDay {
        date,
        user_id: user.map(|user| user.user_id),
        author,
        subject,
        link: if link.is_empty() { None } else { Some(link) },
        content,
    })
}

fn unique_violation(err: sqlx::Error) -> CoreError {
    let taken = err
        .as_database_error()
        .and_then(|db_err| db_err.constraint())
        .is_some_and(|constraint| constraint == "advent_calendar_days_date_index");

    if !taken {
        return CoreError::from(err);
    }

    let mut errors = FieldErrors::new();
    errors.add("date", DATE_TAKEN);

    CoreError::Validation(errors)
}

fn portal_changed() -> Effects {
    Effects::new().page(Site::Forum, "/")
}

pub async fn create_day(data: &DayData, actor_id: i64, db: &mut PgConnection) -> Result<(Day, Effects), CoreError> {
    let mut tx = db.begin().await?;
    let valid = validate(data, None, &mut tx).await?;

    let day = sqlx::query_as!(
        Day,
        r#"
        INSERT INTO advent_calendar_days (date, subject, author, user_id, link, content, inserted_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING id, date, subject, author, user_id, link, content
        "#,
        jiff_sqlx::Date::from(valid.date),
        valid.subject,
        valid.author,
        valid.user_id,
        valid.link,
        valid.content
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&day, Act::Create, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok((day, portal_changed()))
}

pub async fn update_day(
    id: i64,
    data: &DayData,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<(Day, Effects)>, CoreError> {
    let mut tx = db.begin().await?;

    let exists = sqlx::query_scalar!("SELECT id FROM advent_calendar_days WHERE id = $1 FOR UPDATE", id)
        .fetch_optional(&mut *tx)
        .await?;

    if exists.is_none() {
        return Ok(None);
    }

    let valid = validate(data, Some(id), &mut tx).await?;

    let day = sqlx::query_as!(
        Day,
        r#"
        UPDATE advent_calendar_days
        SET date = $1, subject = $2, author = $3, user_id = $4, link = $5, content = $6,
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE id = $7
        RETURNING id, date, subject, author, user_id, link, content
        "#,
        jiff_sqlx::Date::from(valid.date),
        valid.subject,
        valid.author,
        valid.user_id,
        valid.link,
        valid.content,
        id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&day, Act::Update, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Some((day, portal_changed())))
}

pub async fn delete_day(id: i64, actor_id: i64, db: &mut PgConnection) -> Result<Option<(Day, Effects)>, CoreError> {
    let mut tx = db.begin().await?;

    let day = sqlx::query_as!(
        Day,
        "DELETE FROM advent_calendar_days WHERE id = $1 RETURNING id, date, subject, author, user_id, link, content",
        id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(day) = day else {
        return Ok(None);
    };

    auditing::audit(&day, Act::Destroy, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Some((day, portal_changed())))
}
