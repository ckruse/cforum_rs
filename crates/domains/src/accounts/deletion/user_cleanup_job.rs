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
use crate::accounts::delete_user;
use crate::auditing::Act;
use crate::effects::Effects;

#[derive(Serialize, Deserialize, Default)]
pub struct UserCleanupJob;

impl Job for UserCleanupJob {
    const NAME: &'static str = "UserCleanupJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for UserCleanupJob {
    const SCHEDULE: &'static str = "0 1 * * *";
}

impl WorkerJob<AppState> for UserCleanupJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        let mut tx = state.pool.begin().await?;

        let users = sqlx::query_scalar!(
            r#"
            SELECT user_id
            FROM users
            WHERE
                NOT in_deletion
                AND NOT admin
                AND NOT protected
                AND (
                    (
                        COALESCE(last_visit, created_at) + INTERVAL '30 days' <= NOW() AT TIME ZONE 'utc'
                        AND NOT EXISTS (
                            SELECT 1 FROM messages WHERE messages.user_id = users.user_id AND NOT messages.deleted
                        )
                    )
                    OR inactivity_notification_sent_at + INTERVAL '30 days' < NOW() AT TIME ZONE 'utc'
                )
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
