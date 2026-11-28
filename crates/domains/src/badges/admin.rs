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
use sqlx::{Connection, PgConnection, PgExecutor};

use super::{Badge, BadgeMedalType, BadgeType, is_system_slug};
use crate::auditing::{self, Act};
use crate::effects::Effects;
use crate::live::Affected;
use crate::page_cache::Site;

const SYSTEM_FIXED: &str = "Das ist eine System-Medaille, dieser Wert kann nicht geändert werden!";

#[derive(Debug, Clone)]
pub struct AdminListedBadge {
    pub badge_id: i64,
    pub name: String,
    pub slug: String,
    pub badge_medal_type: BadgeMedalType,
    pub badge_type: BadgeType,
    pub score_needed: Option<i32>,
    pub holders: i64,
}

impl AdminListedBadge {
    pub fn is_system(&self) -> bool {
        is_system_slug(&self.slug)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadgeData {
    pub name: String,
    pub slug: String,
    pub order: String,
    pub score_needed: String,
    pub badge_medal_type: String,
    pub badge_type: String,
    pub description: String,
}

impl Default for BadgeData {
    fn default() -> Self {
        Self {
            name: String::new(),
            slug: String::new(),
            order: "0".to_owned(),
            score_needed: String::new(),
            badge_medal_type: BadgeMedalType::Bronze.as_str().to_owned(),
            badge_type: BadgeType::Custom.as_str().to_owned(),
            description: String::new(),
        }
    }
}

impl BadgeData {
    pub fn from_badge(badge: &Badge) -> Self {
        Self {
            name: badge.name.clone(),
            slug: badge.slug.clone(),
            order: badge.order.to_string(),
            score_needed: badge.score_needed.map(|score| score.to_string()).unwrap_or_default(),
            badge_medal_type: badge.badge_medal_type.as_str().to_owned(),
            badge_type: badge.badge_type.as_str().to_owned(),
            description: badge.description.clone().unwrap_or_default(),
        }
    }
}

#[derive(Debug)]
pub enum DeletedBadge {
    Deleted(Badge, Effects),
    System(Badge),
}

pub async fn list_admin_badges(db: impl PgExecutor<'_>) -> Result<Vec<AdminListedBadge>, CoreError> {
    sqlx::query_as!(
        AdminListedBadge,
        r#"
        SELECT
            b.badge_id,
            b.name,
            b.slug,
            b.badge_medal_type,
            b.badge_type,
            b.score_needed,
            (SELECT COUNT(DISTINCT bu.user_id) FROM badges_users bu WHERE bu.badge_id = b.badge_id) AS "holders!"
        FROM badges b
        ORDER BY b."order", b.badge_id
        "#
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn badge_holder_count(badge_id: i64, db: impl PgExecutor<'_>) -> Result<i64, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT COUNT(DISTINCT user_id) AS "holders!" FROM badges_users WHERE badge_id = $1"#,
        badge_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

struct ValidBadge<'a> {
    name: &'a str,
    slug: &'a str,
    order: i32,
    score_needed: Option<i32>,
    badge_medal_type: BadgeMedalType,
    badge_type: BadgeType,
    description: Option<&'a str>,
}

fn non_negative(value: &str) -> Option<i32> {
    value.parse::<i32>().ok().filter(|value| *value >= 0)
}

fn valid_slug(slug: &str) -> bool {
    slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

async fn slug_taken(slug: &str, except: Option<i64>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM badges WHERE slug = $1 AND badge_id IS DISTINCT FROM $2) AS "taken!""#,
        slug,
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn type_taken(badge_type: BadgeType, except: Option<i64>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM badges WHERE badge_type = $1 AND badge_id IS DISTINCT FROM $2) AS "taken!""#,
        badge_type.as_str(),
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn validate<'a>(
    data: &'a BadgeData,
    existing: Option<&Badge>,
    db: &mut PgConnection,
) -> Result<ValidBadge<'a>, CoreError> {
    let mut errors = FieldErrors::new();
    let except = existing.map(|badge| badge.badge_id);
    let system = existing.filter(|badge| badge.is_system());

    let name = data.name.trim();
    validations::required(&mut errors, "name", Some(name), "Bitte geben Sie einen Namen an!");
    validations::max_length(&mut errors, "name", Some(name), 255, "Der Name darf höchstens 255 Zeichen lang sein!");

    let slug = data.slug.trim();
    validations::required(&mut errors, "slug", Some(slug), "Bitte geben Sie einen Slug an!");
    validations::max_length(&mut errors, "slug", Some(slug), 255, "Der Slug darf höchstens 255 Zeichen lang sein!");

    if !valid_slug(slug) {
        errors.add("slug", "Der Slug darf nur Buchstaben, Ziffern, - und _ enthalten!");
    } else if system.is_some_and(|badge| badge.slug != slug) {
        errors.add("slug", SYSTEM_FIXED);
    } else if !slug.is_empty() && slug_taken(slug, except, &mut *db).await? {
        errors.add("slug", "Es gibt bereits eine Medaille mit diesem Slug!");
    }

    let order = non_negative(data.order.trim());

    if order.is_none() {
        errors.add("order", "Die Reihenfolge muss eine ganze Zahl ab 0 sein!");
    }

    let score_needed = data.score_needed.trim();
    let score_needed = if score_needed.is_empty() {
        Some(None)
    } else {
        non_negative(score_needed).map(Some)
    };

    if score_needed.is_none() {
        errors.add("score_needed", "Die benötigten Punkte müssen eine ganze Zahl ab 0 sein!");
    }

    let badge_medal_type = BadgeMedalType::parse(data.badge_medal_type.trim());

    if badge_medal_type.is_none() {
        errors.add("badge_medal_type", "Bitte wählen Sie eine gültige Medaillen-Stufe aus!");
    }

    let badge_type = BadgeType::parse(data.badge_type.trim());

    match badge_type {
        None => errors.add("badge_type", "Bitte wählen Sie eine gültige Medaillen-Art aus!"),
        Some(badge_type) if system.is_some_and(|badge| badge.badge_type != badge_type) => {
            errors.add("badge_type", SYSTEM_FIXED)
        }
        Some(BadgeType::Custom) => {}
        Some(badge_type) => {
            if type_taken(badge_type, except, &mut *db).await? {
                errors.add("badge_type", "Es gibt bereits eine Medaille dieser Art!");
            }
        }
    }

    let description = data.description.trim();

    match (order, score_needed, badge_medal_type, badge_type) {
        (Some(order), Some(score_needed), Some(badge_medal_type), Some(badge_type)) if errors.is_empty() => {
            Ok(ValidBadge {
                name,
                slug,
                order,
                score_needed,
                badge_medal_type,
                badge_type,
                description: Some(description).filter(|description| !description.is_empty()),
            })
        }
        _ => Err(CoreError::Validation(errors)),
    }
}

fn unique_violation(err: sqlx::Error) -> CoreError {
    let constraint = err.as_database_error().and_then(|db_err| db_err.constraint());

    let (field, message) = match constraint {
        Some("badges_slug_key") => ("slug", "Es gibt bereits eine Medaille mit diesem Slug!"),
        Some("badges_badge_type_idx") => ("badge_type", "Es gibt bereits eine Medaille dieser Art!"),
        _ => return CoreError::from(err),
    };

    let mut errors = FieldErrors::new();
    errors.add(field, message);

    CoreError::Validation(errors)
}

async fn holder_ids(badge_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!("SELECT DISTINCT user_id FROM badges_users WHERE badge_id = $1 ORDER BY user_id", badge_id)
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

fn badge_changed(holders: Vec<i64>) -> Effects {
    Effects::new()
        .access_changed(Affected::Users(holders))
        .page(Site::Forum, "/help")
}

pub async fn create_badge(data: &BadgeData, actor_id: i64, db: &mut PgConnection) -> Result<Badge, CoreError> {
    let mut tx = db.begin().await?;
    let valid = validate(data, None, &mut tx).await?;

    let badge = sqlx::query_as!(
        Badge,
        r#"
        INSERT INTO badges (name, slug, "order", score_needed, badge_medal_type, badge_type, description, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING *
        "#,
        valid.name,
        valid.slug,
        valid.order,
        valid.score_needed,
        valid.badge_medal_type as _,
        valid.badge_type.as_str(),
        valid.description
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&badge, Act::Create, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(badge)
}

pub async fn update_badge(
    badge_id: i64,
    data: &BadgeData,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<(Badge, Effects)>, CoreError> {
    let mut tx = db.begin().await?;

    let existing = sqlx::query_as!(Badge, "SELECT * FROM badges WHERE badge_id = $1 FOR UPDATE", badge_id)
        .fetch_optional(&mut *tx)
        .await?;

    let Some(existing) = existing else {
        return Ok(None);
    };

    let valid = validate(data, Some(&existing), &mut tx).await?;

    let badge = sqlx::query_as!(
        Badge,
        r#"
        UPDATE badges
        SET name = $1, slug = $2, "order" = $3, score_needed = $4, badge_medal_type = $5, badge_type = $6,
            description = $7, updated_at = NOW() AT TIME ZONE 'utc'
        WHERE badge_id = $8
        RETURNING *
        "#,
        valid.name,
        valid.slug,
        valid.order,
        valid.score_needed,
        valid.badge_medal_type as _,
        valid.badge_type.as_str(),
        valid.description,
        badge_id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&badge, Act::Update, Some(actor_id), &mut tx).await?;
    let holders = holder_ids(badge_id, &mut *tx).await?;

    tx.commit().await?;

    Ok(Some((badge, badge_changed(holders))))
}

pub async fn delete_badge(
    badge_id: i64,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<DeletedBadge>, CoreError> {
    let mut tx = db.begin().await?;

    let badge = sqlx::query_as!(Badge, "SELECT * FROM badges WHERE badge_id = $1 FOR UPDATE", badge_id)
        .fetch_optional(&mut *tx)
        .await?;

    let Some(badge) = badge else {
        return Ok(None);
    };

    if badge.is_system() {
        return Ok(Some(DeletedBadge::System(badge)));
    }

    let holders = holder_ids(badge_id, &mut *tx).await?;
    auditing::audit(&badge, Act::Destroy, Some(actor_id), &mut tx).await?;

    sqlx::query!("DELETE FROM badges WHERE badge_id = $1", badge_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(Some(DeletedBadge::Deleted(badge, badge_changed(holders))))
}
