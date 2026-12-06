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

use super::remove_file;
use crate::AppState;

#[derive(Serialize, Deserialize, Default)]
pub struct UserExportCleanupJob;

impl Job for UserExportCleanupJob {
    const NAME: &'static str = "UserExportCleanupJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for UserExportCleanupJob {
    const SCHEDULE: &'static str = "0 2 * * *";
}

impl WorkerJob<AppState> for UserExportCleanupJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        let file_names = sqlx::query_scalar!(
            r#"
            DELETE FROM user_exports
            WHERE expires_at <= NOW() AT TIME ZONE 'utc'
            RETURNING file_name
            "#
        )
        .fetch_all(&state.pool)
        .await?;

        for file_name in file_names.into_iter().flatten() {
            remove_file(&state.config.export_dir, &file_name).await;
        }

        Ok(())
    }
}
