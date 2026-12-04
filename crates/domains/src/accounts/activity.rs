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

use cf_jobs::{CronJob, Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::AppState;

#[derive(Serialize, Deserialize, Default)]
pub struct RecalculateActivityJob;

impl Job for RecalculateActivityJob {
    const NAME: &'static str = "RecalculateActivityJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for RecalculateActivityJob {
    const SCHEDULE: &'static str = "17 3 * * *";
}

impl WorkerJob<AppState> for RecalculateActivityJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        sqlx::query!(
            r#"
            UPDATE users
            SET activity = counts.activity
            FROM (
                SELECT u.user_id, COUNT(m.message_id)::int AS activity
                FROM users u
                LEFT JOIN messages m
                    ON m.user_id = u.user_id
                    AND m.created_at >= NOW() - INTERVAL '30 days'
                    AND NOT m.deleted
                    AND NOT m.draft
                GROUP BY u.user_id
            ) counts
            WHERE users.user_id = counts.user_id AND users.activity IS DISTINCT FROM counts.activity
            "#
        )
        .execute(&state.pool)
        .await?;

        Ok(())
    }
}
