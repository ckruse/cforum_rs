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

use cf_jobs::{Job, WorkerError, WorkerJob};
use jiff::SignedDuration;
use serde::{Deserialize, Serialize};

use super::DOCUMENTS_PER_STEP;
use crate::AppState;

#[derive(Serialize, Deserialize)]
pub struct DeleteSearchSectionJob {
    pub search_section_id: i32,
}

impl Job for DeleteSearchSectionJob {
    const NAME: &'static str = "DeleteSearchSectionJob";
    const QUEUE: &'static str = "default";
    const TIMEOUT: Option<SignedDuration> = None;
}

impl WorkerJob<AppState> for DeleteSearchSectionJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        let in_deletion = sqlx::query_scalar!(
            r#"
            SELECT EXISTS(SELECT 1 FROM search_sections WHERE search_section_id = $1 AND in_deletion) AS "exists!"
            "#,
            self.search_section_id
        )
        .fetch_one(&state.pool)
        .await?;

        if !in_deletion {
            return Ok(());
        }

        loop {
            let deleted = super::delete_section_documents_step(self.search_section_id, DOCUMENTS_PER_STEP, &state.pool)
                .await
                .map_err(|error| WorkerError::Retry(error.to_string()))?;

            if deleted == 0 {
                break;
            }
        }

        sqlx::query!(
            "DELETE FROM search_sections WHERE search_section_id = $1 AND in_deletion",
            self.search_section_id
        )
        .execute(&state.pool)
        .await?;

        Ok(())
    }
}
