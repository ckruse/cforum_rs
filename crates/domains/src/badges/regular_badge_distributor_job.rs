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
use cf_jobs::{CronJob, Job, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;

use super::{get_badge_by_slug, grant_badge};
use crate::AppState;
use crate::effects::Effects;

const REGULAR_DAYS: i32 = 30;

#[derive(Serialize, Deserialize, Default)]
pub struct RegularBadgeDistributorJob;

impl Job for RegularBadgeDistributorJob {
    const NAME: &'static str = "RegularBadgeDistributorJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for RegularBadgeDistributorJob {
    const SCHEDULE: &'static str = "10 5 * * *";
}

impl WorkerJob<AppState> for RegularBadgeDistributorJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let mut conn = state.pool.acquire().await?;

        let Some(regular) = get_badge_by_slug("regular", &mut *conn).await? else {
            return Ok(());
        };

        let user_ids = regular_candidates(regular.badge_id, &mut *conn).await?;

        for user_id in user_ids {
            grant_badge(&regular, user_id, &state.config, &mut conn).await?;

            Effects::new()
                .user_changed(user_id)
                .counts_changed(user_id)
                .apply(&state)
                .await;
        }

        Ok(())
    }
}

async fn regular_candidates(badge_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        WITH yesterday AS (
            SELECT (NOW() AT TIME ZONE 'Europe/Berlin')::date - 1 AS day
        ),
        days AS (
            SELECT DISTINCT m.user_id, ((m.created_at AT TIME ZONE 'UTC') AT TIME ZONE 'Europe/Berlin')::date AS day
            FROM messages m
            WHERE m.user_id IS NOT NULL
              AND NOT m.deleted
              AND m.created_at >= (NOW() AT TIME ZONE 'utc') - make_interval(days => $2 + 2)
              AND NOT EXISTS (
                SELECT 1 FROM badges_users bu
                WHERE bu.user_id = m.user_id
                  AND bu.badge_id = $1
              )
        )
        SELECT d.user_id AS "user_id!"
        FROM days d
        CROSS JOIN yesterday y
        WHERE d.day BETWEEN y.day - ($2 - 1) AND y.day
        GROUP BY d.user_id
        HAVING COUNT(*) >= $2
        ORDER BY d.user_id
        "#,
        badge_id,
        REGULAR_DAYS
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}
