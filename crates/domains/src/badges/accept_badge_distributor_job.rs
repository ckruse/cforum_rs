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
use cf_core::config::Config;
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};

use super::answer_badges::grant_answer_badges;
use crate::AppState;
use crate::effects::Effects;

#[derive(Serialize, Deserialize)]
pub struct AcceptBadgeDistributorJob {
    pub message_id: i64,
}

impl Job for AcceptBadgeDistributorJob {
    const NAME: &'static str = "AcceptBadgeDistributorJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<AppState> for AcceptBadgeDistributorJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let mut conn = state.pool.acquire().await?;

        if let Some(user_id) = distribute(self.message_id, &state.config, &mut conn).await? {
            Effects::new()
                .user_changed(user_id)
                .counts_changed(user_id)
                .apply(&state)
                .await;
        }

        Ok(())
    }
}

async fn distribute(message_id: i64, config: &Config, db: &mut PgConnection) -> Result<Option<i64>, CoreError> {
    let mut tx = db.begin().await?;
    let user_id = grant_answer_badges(message_id, config, &mut tx).await?;
    tx.commit().await?;

    Ok(user_id)
}
