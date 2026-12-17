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

use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::effects::Effects;
use crate::live::Affected;
use crate::search::IndexMessageJob;
use crate::{AppState, exports};

#[derive(Serialize, Deserialize)]
pub struct DeleteUserJob {
    pub user_id: i64,
}

impl Job for DeleteUserJob {
    const NAME: &'static str = "DeleteUserJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<AppState> for DeleteUserJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let mut tx = state.pool.begin().await?;

        let message_ids = sqlx::query_scalar!("SELECT message_id FROM messages WHERE user_id = $1", self.user_id)
            .fetch_all(&mut *tx)
            .await?;

        let export_file = sqlx::query_scalar!("SELECT file_name FROM user_exports WHERE user_id = $1", self.user_id)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();

        let deleted =
            sqlx::query!("DELETE FROM users WHERE user_id = $1 AND in_deletion = true AND NOT protected", self.user_id)
                .execute(&mut *tx)
                .await?;

        let mut effects = Effects::new().access_changed(Affected::Users(vec![self.user_id]));

        if deleted.rows_affected() > 0 {
            cf_jobs::enqueue_many(message_ids.into_iter().map(|message_id| IndexMessageJob { message_id }), &mut tx)
                .await?;

            effects = effects.all_pages();
        }

        tx.commit().await?;

        if deleted.rows_affected() > 0
            && let Some(file_name) = export_file
        {
            exports::remove_file(&state.config.export_dir, &file_name).await;
        }

        effects.apply(&state).await;

        Ok(())
    }
}
