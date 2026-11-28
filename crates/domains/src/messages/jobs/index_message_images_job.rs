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
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};
use url::Url;

use super::load_message;
use crate::messages::{Message, MessageFormat};
use crate::{AppState, messages};

#[derive(Serialize, Deserialize)]
pub struct IndexMessageImagesJob {
    pub message_id: i64,
}

#[derive(Debug, thiserror::Error)]
enum JobError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("DB error: {0}")]
    Db(#[from] sqlx::Error),
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        Self::Retry(value.to_string())
    }
}

impl Job for IndexMessageImagesJob {
    const NAME: &'static str = "IndexMessageImagesJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<AppState> for IndexMessageImagesJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        index_message_images(&state, self.message_id).await?;
        Ok(())
    }
}

async fn index_message_images(state: &AppState, message_id: i64) -> Result<(), JobError> {
    let Some((_, message)) = load_message(state, message_id).await? else {
        return Ok(());
    };

    let filenames = image_filenames(state, &message);

    let mut tx = state.pool.begin().await?;

    messages::delete_image_references(message_id, &mut *tx).await?;
    messages::add_image_references(message_id, &filenames, &mut *tx).await?;

    tx.commit().await?;

    Ok(())
}

fn image_filenames(state: &AppState, message: &Message) -> Vec<String> {
    let sources = match message.format {
        MessageFormat::Cforum => {
            let base = Url::parse(&state.config.base_url).unwrap_or_else(|_| Url::parse("http://localhost/").unwrap());
            cf_markdown::image_sources(&cf_markdown::legacy::to_markdown(&message.content, &base))
        }

        _ => cf_markdown::image_sources(&message.content),
    };

    sources
        .iter()
        .filter_map(|source| source.strip_prefix("/images/"))
        .map(|filename| filename.split('?').next().unwrap_or(filename).to_owned())
        .collect()
}
