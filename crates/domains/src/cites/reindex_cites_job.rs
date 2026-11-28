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

use std::time::Duration;

use cf_core::CoreError;
use cf_jobs::{Job, WorkerJob};
use jiff::SignedDuration;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use super::Cite;
use super::index_cite_job::{JobError, index_cite};
use crate::AppState;

const BATCH_SIZE: i64 = 500;
const BATCH_PAUSE: Duration = Duration::from_secs(1);

#[derive(Serialize, Deserialize, Default)]
pub struct ReindexCitesJob {
    #[serde(default)]
    pub after_cite_id: i64,
}

impl Job for ReindexCitesJob {
    const NAME: &'static str = "ReindexCitesJob";
    const QUEUE: &'static str = "default";
    const TIMEOUT: Option<SignedDuration> = None;
}

impl WorkerJob<AppState> for ReindexCitesJob {
    async fn execute(&self, state: AppState, job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        reindex(self.after_cite_id, &state, job.id).await?;
        Ok(())
    }
}

async fn reindex(after_cite_id: i64, state: &AppState, job_id: i64) -> Result<(), JobError> {
    remove_orphans(&state.pool).await?;

    let mut after = after_cite_id;
    let mut indexed = 0;

    loop {
        let mut tx = state.pool.begin().await.map_err(CoreError::from)?;

        let batch: Vec<Cite> = sqlx::query_as("SELECT * FROM cites WHERE cite_id > $1 ORDER BY cite_id LIMIT $2")
            .bind(after)
            .bind(BATCH_SIZE)
            .fetch_all(&mut *tx)
            .await
            .map_err(CoreError::from)?;

        let Some(last) = batch.last() else {
            break;
        };
        after = last.cite_id;

        for cite in &batch {
            index_cite(state, cite, &mut tx).await?;
            indexed += 1;
        }

        let progress = ReindexCitesJob { after_cite_id: after };
        cf_jobs::update_payload(job_id, &progress, &mut tx).await?;

        tx.commit().await.map_err(CoreError::from)?;

        tracing::info!(after, indexed, "reindexed cites batch");

        tokio::time::sleep(BATCH_PAUSE).await;
    }

    Ok(())
}

async fn remove_orphans(db: &PgPool) -> Result<(), JobError> {
    sqlx::query!(
        r#"
        DELETE FROM search_documents d
        USING search_sections s
        WHERE
          s.search_section_id = d.search_section_id
          AND s.section_type = 'cites'
          AND NOT EXISTS (SELECT 1 FROM cites c WHERE c.cite_id = d.reference_id)
        "#
    )
    .execute(db)
    .await
    .map_err(CoreError::from)?;

    Ok(())
}
