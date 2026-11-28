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
use cf_jobs::{CronJob, Job, WorkerError, WorkerJob};
use serde::{Deserialize, Serialize};

use super::{delete, records};
use crate::AppState;

const BATCH_SIZE: i64 = 100;

#[derive(Serialize, Deserialize, Default)]
pub struct CleanImagesJob;

impl Job for CleanImagesJob {
    const NAME: &'static str = "CleanImagesJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for CleanImagesJob {
    const SCHEDULE: &'static str = "0 0 * * *";
}

impl WorkerJob<AppState> for CleanImagesJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        Ok(clean_images(&state).await?)
    }
}

async fn clean_images(state: &AppState) -> Result<(), CoreError> {
    let mut conn = state.pool.acquire().await?;
    let mut after_id = 0;

    loop {
        let orphans = records::orphans(after_id, BATCH_SIZE, &mut *conn).await?;

        let Some(last) = orphans.last() else {
            return Ok(());
        };

        after_id = last.medium_id;

        let filenames = orphans
            .iter()
            .map(|medium| medium.filename.as_str())
            .collect::<Vec<_>>();
        let referenced = records::referenced_in_content(&filenames, &mut *conn).await?;

        for medium in orphans.iter().filter(|medium| !referenced.contains(&medium.filename)) {
            delete(&state.config.media_dir, medium, None, &mut conn).await?;
        }
    }
}
