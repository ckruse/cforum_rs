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
pub struct ForumStatsJob;

impl Job for ForumStatsJob {
    const NAME: &'static str = "ForumStatsJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for ForumStatsJob {
    const SCHEDULE: &'static str = "0 0 * * *";
}

impl WorkerJob<AppState> for ForumStatsJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        tracing::info!("regenerating forum statistics");

        sqlx::query!("SELECT gen_forum_stats(forum_id::integer) FROM forums")
            .fetch_all(&state.pool)
            .await?;

        Ok(())
    }
}
