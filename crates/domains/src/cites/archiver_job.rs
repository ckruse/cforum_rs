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
use cf_jobs::{CronJob, EnqueueOpts, Job, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use super::{Cite, IndexCiteJob, remove};
use crate::AppState;
use crate::auditing::{self, Act};
use crate::effects::Effects;

#[derive(Serialize, Deserialize, Default)]
pub struct CiteArchiverJob;

impl Job for CiteArchiverJob {
    const NAME: &'static str = "CiteArchiverJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for CiteArchiverJob {
    const SCHEDULE: &'static str = "0 0 * * *";
}

#[derive(Debug, thiserror::Error)]
enum JobError {
    #[error("{0}")]
    Core(#[from] CoreError),
    #[error("{0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("{0}")]
    Jobs(#[from] cf_jobs::JobError),
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        cf_jobs::WorkerError::Retry(value.to_string())
    }
}

impl WorkerJob<AppState> for CiteArchiverJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let Some(weeks) = state.settings(None).cites_min_age_to_archive else {
            return Ok(());
        };

        if weeks <= 0 {
            return Ok(());
        }

        for cite_id in candidates(weeks, &state.pool).await? {
            let notified = archive_cite(cite_id, &state.pool).await?;
            Effects::new().counts_changed_for(notified).apply(&state).await;
        }

        Ok(())
    }
}

async fn candidates(weeks: i64, db: &PgPool) -> Result<Vec<i64>, JobError> {
    let cite_ids = sqlx::query_scalar!(
        r#"
        SELECT cite_id
        FROM cites
        WHERE NOT archived AND created_at < NOW() AT TIME ZONE 'utc' - make_interval(weeks => $1::int)
        ORDER BY cite_id
        "#,
        weeks as i32
    )
    .fetch_all(db)
    .await?;

    Ok(cite_ids)
}

async fn archive_cite(cite_id: i64, db: &PgPool) -> Result<Vec<i64>, JobError> {
    let mut tx = db.begin().await?;

    let cite: Option<Cite> = sqlx::query_as("SELECT * FROM cites WHERE cite_id = $1 AND NOT archived FOR UPDATE")
        .bind(cite_id)
        .fetch_optional(&mut *tx)
        .await?;

    let Some(cite) = cite else {
        return Ok(Vec::new());
    };

    let score = sqlx::query_scalar!(
        r#"
        SELECT COALESCE(SUM(CASE vote_type WHEN 1 THEN 1 WHEN 0 THEN -1 ELSE 0 END), 0) AS "score!"
        FROM cites_votes
        WHERE cite_id = $1
        "#,
        cite_id
    )
    .fetch_one(&mut *tx)
    .await?;

    let notified = if score <= 0 {
        tracing::info!(cite_id, score, "discarding cite");
        remove(&cite, Act::ArchiveDelete, None, &mut tx).await?
    } else {
        tracing::info!(cite_id, score, "archiving cite");

        let cite: Cite = sqlx::query_as(
            "UPDATE cites SET archived = true, updated_at = NOW() AT TIME ZONE 'utc' WHERE cite_id = $1 RETURNING *",
        )
        .bind(cite_id)
        .fetch_one(&mut *tx)
        .await?;

        auditing::audit(&cite, Act::Archive, None, &mut tx).await?;
        cf_jobs::enqueue(IndexCiteJob { cite_id }, EnqueueOpts::default(), &mut tx).await?;
        Vec::new()
    };

    tx.commit().await?;

    Ok(notified)
}
