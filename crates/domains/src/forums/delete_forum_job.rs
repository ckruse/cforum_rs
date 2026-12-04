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

use crate::effects::Effects;
use crate::search::{self, DOCUMENTS_PER_STEP};
use crate::{AppState, notifications};

const THREADS_PER_STEP: i64 = 100;

#[derive(Serialize, Deserialize)]
pub struct DeleteForumJob {
    pub forum_id: i64,
}

impl Job for DeleteForumJob {
    const NAME: &'static str = "DeleteForumJob";
    const QUEUE: &'static str = "default";
    const TIMEOUT: Option<SignedDuration> = None;
}

impl WorkerJob<AppState> for DeleteForumJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        let in_deletion = sqlx::query_scalar!(
            r#"SELECT EXISTS(SELECT 1 FROM forums WHERE forum_id = $1 AND in_deletion) AS "exists!""#,
            self.forum_id
        )
        .fetch_one(&state.pool)
        .await?;

        if !in_deletion {
            return Ok(());
        }

        loop {
            let deleted = search::delete_forum_documents_step(self.forum_id, DOCUMENTS_PER_STEP, &state.pool)
                .await
                .map_err(|error| WorkerError::Retry(error.to_string()))?;

            if deleted == 0 {
                break;
            }
        }

        let notified = notifications::delete_forum_message_notifications(self.forum_id, &state.pool)
            .await
            .map_err(|error| WorkerError::Retry(error.to_string()))?;

        loop {
            let deleted = sqlx::query!(
                r#"
                DELETE FROM threads
                WHERE thread_id IN (SELECT thread_id FROM threads WHERE forum_id = $1 LIMIT $2)
                "#,
                self.forum_id,
                THREADS_PER_STEP
            )
            .execute(&state.pool)
            .await?;

            if deleted.rows_affected() == 0 {
                break;
            }
        }

        sqlx::query!("DELETE FROM forums WHERE forum_id = $1 AND in_deletion", self.forum_id)
            .execute(&state.pool)
            .await?;

        state
            .reload_search_sections()
            .await
            .map_err(|error| WorkerError::Retry(error.to_string()))?;

        state
            .reload_settings()
            .await
            .map_err(|error| WorkerError::Retry(error.to_string()))?;

        Effects::new()
            .all_pages()
            .counts_changed_for(notified)
            .apply(&state)
            .await;

        Ok(())
    }
}
