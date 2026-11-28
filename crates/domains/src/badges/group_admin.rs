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
use jiff_sqlx::DateTime;
use sqlx::{Connection, PgConnection, PgExecutor};

use super::BadgeGroupRecord;
use crate::auditing::{self, Act};
use crate::effects::Effects;
use crate::page_cache::Site;

const NAME_TAKEN: &str = "Es gibt bereits eine Medaillen-Gruppe mit diesem Namen!";

#[derive(Debug, Clone)]
pub struct AdminListedBadgeGroup {
    pub badge_group_id: i64,
    pub name: String,
    pub badges: i64,
    pub updated_at: DateTime,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BadgeGroupData {
    pub name: String,
    pub badge_ids: Vec<i64>,
}

impl BadgeGroupData {
    pub fn from_group(group: &BadgeGroupRecord, badge_ids: Vec<i64>) -> Self {
        Self {
            name: group.name.clone(),
            badge_ids,
        }
    }
}

pub async fn list_admin_badge_groups(db: impl PgExecutor<'_>) -> Result<Vec<AdminListedBadgeGroup>, CoreError> {
    sqlx::query_as!(
        AdminListedBadgeGroup,
        r#"
        SELECT
            bg.badge_group_id,
            bg.name,
            (SELECT COUNT(*) FROM badges_badge_groups bbg WHERE bbg.badge_group_id = bg.badge_group_id) AS "badges!",
            bg.updated_at
        FROM badge_groups bg
        ORDER BY LOWER(bg.name), bg.badge_group_id
        "#
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get_badge_group(
    badge_group_id: i64,
    db: impl PgExecutor<'_>,
) -> Result<Option<BadgeGroupRecord>, CoreError> {
    sqlx::query_as!(BadgeGroupRecord, "SELECT * FROM badge_groups WHERE badge_group_id = $1", badge_group_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn list_group_badge_ids(badge_group_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        "SELECT badge_id FROM badges_badge_groups WHERE badge_group_id = $1 ORDER BY badge_id",
        badge_group_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn badge_group_badge_count(badge_group_id: i64, db: impl PgExecutor<'_>) -> Result<i64, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "badges!" FROM badges_badge_groups WHERE badge_group_id = $1"#,
        badge_group_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

struct ValidBadgeGroup<'a> {
    name: &'a str,
    badge_ids: Vec<i64>,
}

async fn name_taken(name: &str, except: Option<i64>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM badge_groups WHERE LOWER(name) = LOWER($1) AND badge_group_id IS DISTINCT FROM $2
        ) AS "taken!"
        "#,
        name,
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn existing_badge_ids(badge_ids: &[i64], db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!("SELECT badge_id FROM badges WHERE badge_id = ANY($1) ORDER BY badge_id", badge_ids)
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

async fn validate<'a>(
    data: &'a BadgeGroupData,
    existing: Option<&BadgeGroupRecord>,
    db: &mut PgConnection,
) -> Result<ValidBadgeGroup<'a>, CoreError> {
    let mut errors = FieldErrors::new();
    let name = data.name.trim();

    validations::required(&mut errors, "name", Some(name), "Bitte geben Sie einen Namen an!");
    validations::max_length(&mut errors, "name", Some(name), 255, "Der Name darf höchstens 255 Zeichen lang sein!");

    let except = existing.map(|group| group.badge_group_id);

    if !name.is_empty() && name_taken(name, except, &mut *db).await? {
        errors.add("name", NAME_TAKEN);
    }

    errors.into_result()?;

    let badge_ids = existing_badge_ids(&data.badge_ids, &mut *db).await?;

    Ok(ValidBadgeGroup { name, badge_ids })
}

fn unique_violation(err: sqlx::Error) -> CoreError {
    let name_conflict = err
        .as_database_error()
        .is_some_and(|db_err| db_err.constraint() == Some("badge_groups_lower_idx"));

    if !name_conflict {
        return CoreError::from(err);
    }

    let mut errors = FieldErrors::new();
    errors.add("name", NAME_TAKEN);

    CoreError::Validation(errors)
}

async fn replace_badges(badge_group_id: i64, badge_ids: &[i64], db: &mut PgConnection) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM badges_badge_groups WHERE badge_group_id = $1", badge_group_id)
        .execute(&mut *db)
        .await?;

    sqlx::query!(
        "INSERT INTO badges_badge_groups (badge_group_id, badge_id) SELECT $1, UNNEST($2::bigint[])",
        badge_group_id,
        badge_ids
    )
    .execute(&mut *db)
    .await?;

    Ok(())
}

fn help_changed() -> Effects {
    Effects::new().page(Site::Forum, "/help")
}

pub async fn create_badge_group(
    data: &BadgeGroupData,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<(BadgeGroupRecord, Effects), CoreError> {
    let mut tx = db.begin().await?;
    let valid = validate(data, None, &mut tx).await?;

    let group = sqlx::query_as!(
        BadgeGroupRecord,
        r#"
        INSERT INTO badge_groups (name, created_at, updated_at)
        VALUES ($1, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING *
        "#,
        valid.name
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    replace_badges(group.badge_group_id, &valid.badge_ids, &mut tx).await?;
    auditing::audit(&group, Act::Create, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok((group, help_changed()))
}

pub async fn update_badge_group(
    badge_group_id: i64,
    data: &BadgeGroupData,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<(BadgeGroupRecord, Effects)>, CoreError> {
    let mut tx = db.begin().await?;

    let existing = sqlx::query_as!(
        BadgeGroupRecord,
        "SELECT * FROM badge_groups WHERE badge_group_id = $1 FOR UPDATE",
        badge_group_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(existing) = existing else {
        return Ok(None);
    };

    let valid = validate(data, Some(&existing), &mut tx).await?;

    let group = sqlx::query_as!(
        BadgeGroupRecord,
        r#"
        UPDATE badge_groups
        SET name = $1, updated_at = NOW() AT TIME ZONE 'utc'
        WHERE badge_group_id = $2
        RETURNING *
        "#,
        valid.name,
        badge_group_id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    replace_badges(badge_group_id, &valid.badge_ids, &mut tx).await?;
    auditing::audit(&group, Act::Update, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Some((group, help_changed())))
}

pub async fn delete_badge_group(
    badge_group_id: i64,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<(BadgeGroupRecord, Effects)>, CoreError> {
    let mut tx = db.begin().await?;

    let group = sqlx::query_as!(
        BadgeGroupRecord,
        "SELECT * FROM badge_groups WHERE badge_group_id = $1 FOR UPDATE",
        badge_group_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(group) = group else {
        return Ok(None);
    };

    auditing::audit(&group, Act::Destroy, Some(actor_id), &mut tx).await?;

    sqlx::query!("DELETE FROM badge_groups WHERE badge_group_id = $1", badge_group_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(Some((group, help_changed())))
}
