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
use cf_jobs::{EnqueueOpts, Job, WorkerError, WorkerJob};
use jiff::SignedDuration;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{ExportReadyMailerJob, archive, data, export_path, get_export, remove_file};
use crate::AppState;

#[derive(Serialize, Deserialize)]
pub struct UserExportJob {
    pub user_id: i64,
}

impl Job for UserExportJob {
    const NAME: &'static str = "UserExportJob";
    const QUEUE: &'static str = "default";
    const TIMEOUT: Option<SignedDuration> = Some(SignedDuration::from_hours(1));
}

impl WorkerJob<AppState> for UserExportJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        let mut conn = state.pool.acquire().await?;

        let Some(export) = get_export(self.user_id, &mut *conn).await? else {
            return Ok(());
        };

        if !export.is_pending() {
            return Ok(());
        }

        let sections = data::sections(self.user_id, &mut conn).await?;
        let files = data::files(self.user_id, &state.config, &mut conn).await?;

        let file_name = format!("{}-{}.zip", self.user_id, Uuid::new_v4());
        let target = export_path(&state.config.export_dir, &file_name)
            .ok_or_else(|| CoreError::General("invalid export path".to_owned()))?;

        tokio::task::spawn_blocking(move || archive::write(&target, &sections, &files))
            .await
            .map_err(|error| WorkerError::Retry(error.to_string()))?
            .map_err(|error| WorkerError::Retry(error.to_string()))?;

        let mut tx = state.pool.begin().await?;

        let finished = sqlx::query!(
            r#"
            UPDATE user_exports
            SET
                file_name = $1,
                finished_at = NOW() AT TIME ZONE 'utc',
                expires_at = NOW() AT TIME ZONE 'utc' + INTERVAL '7 days'
            WHERE user_export_id = $2 AND finished_at IS NULL
            "#,
            file_name,
            export.user_export_id
        )
        .execute(&mut *tx)
        .await?;

        if finished.rows_affected() == 0 {
            tx.rollback().await?;
            remove_file(&state.config.export_dir, &file_name).await;
            return Ok(());
        }

        cf_jobs::enqueue(ExportReadyMailerJob { user_id: self.user_id }, EnqueueOpts::default(), &mut tx).await?;

        tx.commit().await?;

        Ok(())
    }
}
