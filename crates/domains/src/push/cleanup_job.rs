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

use cf_jobs::{CronJob, Job, WorkerError, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::AppState;

#[derive(Serialize, Deserialize, Default)]
pub struct PushSubscriptionCleanupJob;

impl Job for PushSubscriptionCleanupJob {
    const NAME: &'static str = "PushSubscriptionCleanupJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for PushSubscriptionCleanupJob {
    const SCHEDULE: &'static str = "30 2 * * *";
}

impl WorkerJob<AppState> for PushSubscriptionCleanupJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        sqlx::query!(
            r#"
            DELETE FROM push_subscriptions
            WHERE deactivated_at < NOW() AT TIME ZONE 'utc' - INTERVAL '30 days'
            "#
        )
        .execute(&state.pool)
        .await?;

        Ok(())
    }
}
