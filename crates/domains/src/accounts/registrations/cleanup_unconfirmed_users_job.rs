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
use crate::accounts::delete_user;
use crate::auditing::Act;
use crate::effects::Effects;

#[derive(Serialize, Deserialize, Default)]
pub struct CleanupUnconfirmedUsersJob;

impl Job for CleanupUnconfirmedUsersJob {
    const NAME: &'static str = "CleanupUnconfirmedUsersJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for CleanupUnconfirmedUsersJob {
    const SCHEDULE: &'static str = "0 1 * * *";
}

impl WorkerJob<AppState> for CleanupUnconfirmedUsersJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let mut tx = state.pool.begin().await?;

        let users = sqlx::query_scalar!(
            r#"
            SELECT user_id
            FROM users
            WHERE
                confirmed_at IS NULL
                AND GREATEST(created_at, confirmation_sent_at) + INTERVAL '48 hours' <= NOW() AT TIME ZONE 'utc'
                AND NOT in_deletion
                AND NOT protected
            ORDER BY user_id
            "#
        )
        .fetch_all(&mut *tx)
        .await?;

        let mut effects = Effects::new();

        for user_id in users {
            let deleted = delete_user(user_id, Act::Autodestroy, None, &mut tx).await?;

            effects = effects.merge(deleted);
        }

        tx.commit().await?;
        effects.apply(&state).await;

        Ok(())
    }
}
