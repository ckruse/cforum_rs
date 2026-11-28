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

use super::{Badge, grant_badge};
use crate::AppState;
use crate::effects::Effects;

#[derive(Serialize, Deserialize)]
pub struct ScoreBadgeDistributorJob {
    pub user_id: i64,
}

impl Job for ScoreBadgeDistributorJob {
    const NAME: &'static str = "ScoreBadgeDistributorJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<AppState> for ScoreBadgeDistributorJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let mut conn = state.pool.acquire().await?;
        let granted = distribute(self.user_id, &state.config, &mut conn).await?;

        if granted {
            Effects::new()
                .user_changed(self.user_id)
                .counts_changed(self.user_id)
                .apply(&state)
                .await;
        }

        Ok(())
    }
}

async fn distribute(user_id: i64, config: &Config, db: &mut PgConnection) -> Result<bool, CoreError> {
    let mut tx = db.begin().await?;
    let granted = grant_badges_by_score(user_id, config, &mut tx).await?;
    tx.commit().await?;

    Ok(granted)
}

pub(super) async fn grant_badges_by_score(
    user_id: i64,
    config: &Config,
    db: &mut PgConnection,
) -> Result<bool, CoreError> {
    sqlx::query!("SELECT 1 AS locked FROM users WHERE user_id = $1 FOR UPDATE", user_id)
        .fetch_optional(&mut *db)
        .await?;

    let badges = sqlx::query_as!(
        Badge,
        r#"
        SELECT b.*
        FROM badges b
        WHERE b.score_needed <= (SELECT score FROM users WHERE user_id = $1)
          AND NOT EXISTS (SELECT 1 FROM badges_users bu WHERE bu.badge_id = b.badge_id AND bu.user_id = $1)
        ORDER BY b.badge_id
        "#,
        user_id
    )
    .fetch_all(&mut *db)
    .await?;

    for badge in &badges {
        grant_badge(badge, user_id, config, db).await?;
    }

    Ok(!badges.is_empty())
}
