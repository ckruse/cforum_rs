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
use cf_core::config::Config;
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};

use super::{get_badge_by_slug, grant_badge, grant_once, lock_users};
use crate::AppState;
use crate::effects::Effects;

const MESSAGE_COUNT_BADGES: [(i64, &str); 10] = [
    (100, "chisel"),
    (1000, "brush"),
    (2500, "quill"),
    (5000, "pen"),
    (7500, "printing_press"),
    (10_000, "typewriter"),
    (20_000, "matrix_printer"),
    (30_000, "inkjet_printer"),
    (40_000, "laser_printer"),
    (50_000, "1000_monkeys"),
];

const TIME_OF_DAY_BADGES: [(i32, i32, &str); 2] = [(0, 3, "night_owl"), (5, 6, "early_bird")];
const TIME_OF_DAY_LIMIT: i64 = 10;
const RESCUE_AFTER_HOURS: i32 = 24;

#[derive(Serialize, Deserialize)]
pub struct NewMessageBadgeDistributorJob {
    pub message_id: i64,
}

impl Job for NewMessageBadgeDistributorJob {
    const NAME: &'static str = "NewMessageBadgeDistributorJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<AppState> for NewMessageBadgeDistributorJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let mut conn = state.pool.acquire().await?;
        let user_id = distribute(self.message_id, &state.config, &mut conn).await?;

        if let Some(user_id) = user_id {
            Effects::new()
                .user_changed(user_id)
                .counts_changed(user_id)
                .apply(&state)
                .await;
        }

        Ok(())
    }
}

struct NewMessage {
    user_id: Option<i64>,
    parent_id: Option<i64>,
    parent_author_id: Option<i64>,
    parent_upvotes: Option<i32>,
}

async fn distribute(message_id: i64, config: &Config, db: &mut PgConnection) -> Result<Option<i64>, CoreError> {
    let mut tx = db.begin().await?;

    let message = sqlx::query_as!(
        NewMessage,
        r#"
        SELECT m.user_id, p.message_id AS "parent_id?", p.user_id AS parent_author_id, p.upvotes AS "parent_upvotes?"
        FROM messages m
        LEFT JOIN messages p ON p.message_id = m.parent_id
        WHERE m.message_id = $1
        "#,
        message_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(message) = message else {
        return Ok(None);
    };

    let Some(user_id) = message.user_id else {
        return Ok(None);
    };

    lock_users(&[user_id], &mut tx).await?;

    let by_count = grant_message_count_badges(user_id, config, &mut tx).await?;
    let teacher = grant_teacher_badge(&message, user_id, config, &mut tx).await?;
    let rescuer = grant_rescuer_badge(message_id, user_id, config, &mut tx).await?;
    let time_of_day = grant_time_of_day_badges(message_id, user_id, config, &mut tx).await?;

    tx.commit().await?;

    if by_count || teacher || rescuer || time_of_day {
        Ok(Some(user_id))
    } else {
        Ok(None)
    }
}

async fn grant_message_count_badges(user_id: i64, config: &Config, db: &mut PgConnection) -> Result<bool, CoreError> {
    let messages =
        sqlx::query_scalar!(r#"SELECT COUNT(*) AS "count!" FROM messages WHERE user_id = $1 AND NOT deleted"#, user_id)
            .fetch_one(&mut *db)
            .await?;

    let mut granted = false;

    for (needed, slug) in MESSAGE_COUNT_BADGES {
        if messages >= needed && grant_once(slug, user_id, config, db).await? {
            granted = true;
        }
    }

    Ok(granted)
}

async fn grant_teacher_badge(
    message: &NewMessage,
    user_id: i64,
    config: &Config,
    db: &mut PgConnection,
) -> Result<bool, CoreError> {
    let Some(parent_id) = message.parent_id else {
        return Ok(false);
    };

    if message.parent_upvotes.unwrap_or_default() < 1 || message.parent_author_id == Some(user_id) {
        return Ok(false);
    }

    let Some(teacher) = get_badge_by_slug("teacher", &mut *db).await? else {
        return Ok(false);
    };

    let voted_or_teacher = sqlx::query_scalar!(
        r#"
        SELECT EXISTS(SELECT 1 FROM votes WHERE user_id = $1 AND message_id = $2)
            OR EXISTS(SELECT 1 FROM badges_users WHERE user_id = $1 AND badge_id = $3) AS "exists!"
        "#,
        user_id,
        parent_id,
        teacher.badge_id
    )
    .fetch_one(&mut *db)
    .await?;

    if voted_or_teacher {
        return Ok(false);
    }

    grant_badge(&teacher, user_id, config, db).await?;

    Ok(true)
}

async fn grant_rescuer_badge(
    message_id: i64,
    user_id: i64,
    config: &Config,
    db: &mut PgConnection,
) -> Result<bool, CoreError> {
    let rescued = sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM messages m
            JOIN threads t ON t.thread_id = m.thread_id
            JOIN messages r ON r.message_id = t.message_id
            WHERE m.message_id = $1
              AND m.parent_id IS NOT NULL
              AND NOT m.deleted
              AND NOT r.deleted
              AND r.user_id IS DISTINCT FROM m.user_id
              AND COALESCE(r.flags->>'no-answer-admin', r.flags->>'no-answer', 'no') <> 'yes'
              AND m.created_at >= r.created_at + make_interval(hours => $2)
              AND NOT EXISTS (
                SELECT 1
                FROM messages o
                WHERE o.thread_id = m.thread_id
                  AND o.message_id <> m.message_id
                  AND o.parent_id IS NOT NULL
                  AND NOT o.deleted
                  AND NOT o.draft
                  AND o.created_at <= m.created_at
                  AND CASE
                    WHEN r.user_id IS NULL THEN o.author IS DISTINCT FROM r.author
                    ELSE o.user_id IS DISTINCT FROM r.user_id
                  END
              )
        ) AS "rescued!"
        "#,
        message_id,
        RESCUE_AFTER_HOURS
    )
    .fetch_one(&mut *db)
    .await?;

    if !rescued {
        return Ok(false);
    }

    grant_once("rescuer", user_id, config, db).await
}

async fn grant_time_of_day_badges(
    message_id: i64,
    user_id: i64,
    config: &Config,
    db: &mut PgConnection,
) -> Result<bool, CoreError> {
    let hour = sqlx::query_scalar!(
        r#"
        SELECT EXTRACT(HOUR FROM (created_at AT TIME ZONE 'UTC') AT TIME ZONE 'Europe/Berlin')::int AS "hour!"
        FROM messages
        WHERE message_id = $1
        "#,
        message_id
    )
    .fetch_one(&mut *db)
    .await?;

    let mut granted = false;

    for (from, to, slug) in TIME_OF_DAY_BADGES {
        if hour < from || hour > to {
            continue;
        }

        let messages = sqlx::query_scalar!(
            r#"
            SELECT COUNT(*) AS "count!"
            FROM messages
            WHERE user_id = $1
              AND NOT deleted
              AND EXTRACT(HOUR FROM (created_at AT TIME ZONE 'UTC') AT TIME ZONE 'Europe/Berlin')::int BETWEEN $2 AND $3
            "#,
            user_id,
            from,
            to
        )
        .fetch_one(&mut *db)
        .await?;

        if messages >= TIME_OF_DAY_LIMIT && grant_once(slug, user_id, config, db).await? {
            granted = true;
        }
    }

    Ok(granted)
}
