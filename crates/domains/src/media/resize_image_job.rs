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
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

use super::{ScaleError, records, write_versions};
use crate::AppState;

#[derive(Debug, Serialize, Deserialize)]
pub struct ResizeImageJob {
    pub medium_id: i64,
}

impl Job for ResizeImageJob {
    const NAME: &'static str = "ResizeImageJob";
    const QUEUE: &'static str = "default";
}

impl ResizeImageJob {
    pub async fn enqueue(medium_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
        let opts = EnqueueOpts {
            dedup_key: Some(format!("resize-image-{medium_id}")),
            run_at: None,
        };

        cf_jobs::enqueue(Self { medium_id }, opts, db).await?;

        Ok(())
    }
}

impl WorkerJob<AppState> for ResizeImageJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        let filename = records::filename(self.medium_id, &state.pool).await?;

        let Some(filename) = filename else {
            return Ok(());
        };

        let media_dir = state.config.media_dir.clone();

        let written = tokio::task::spawn_blocking(move || write_versions(&media_dir, &filename))
            .await
            .map_err(|error| WorkerError::Retry(error.to_string()))?;

        match written {
            Ok(()) => Ok(()),
            Err(ScaleError::Undecodable(error)) => Err(WorkerError::Permanent(error)),
            Err(error @ ScaleError::TooLarge) => Err(WorkerError::Permanent(error.to_string())),
            Err(ScaleError::Io(error)) => Err(WorkerError::Retry(error.to_string())),
        }
    }
}
