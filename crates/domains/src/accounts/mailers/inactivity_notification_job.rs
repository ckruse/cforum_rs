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

use cf_jobs::{CronJob, EnqueueOpts, Job, WorkerError, WorkerJob};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::InactivityNotificationMailerJob;
use crate::{AppState, accounts};

#[derive(Serialize, Deserialize, Default)]
pub struct InactivityNotificationJob;

impl Job for InactivityNotificationJob {
    const NAME: &'static str = "InactivityNotificationJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for InactivityNotificationJob {
    const SCHEDULE: &'static str = "17 4 * * *";
}

impl WorkerJob<AppState> for InactivityNotificationJob {
    async fn execute(&self, state: AppState, job: &cf_jobs::Model) -> Result<(), WorkerError> {
        let today = job.run_at.to_jiff().to_zoned_datetime(TimeZone::UTC).date();
        let mut conn = state.pool.acquire().await?;

        for (years, max_messages) in accounts::INACTIVITY_LIMITS {
            let users = accounts::inactivity_candidates(years, max_messages, today, &mut *conn).await?;

            for user_id in users {
                let opts = EnqueueOpts {
                    run_at: None,
                    dedup_key: Some(format!("inactivity:{user_id}:{today}")),
                };

                cf_jobs::enqueue(InactivityNotificationMailerJob { user_id, years }, opts, &mut conn).await?;
            }
        }

        Ok(())
    }
}
