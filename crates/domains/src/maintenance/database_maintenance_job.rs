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

use cf_jobs::{CronJob, EnqueueOpts, Job, JobError, WorkerJob};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use super::DatabaseMaintenanceMailerJob;
use crate::AppState;

const SECONDS_PER_WEEK: i64 = 7 * 24 * 60 * 60;

#[derive(Serialize, Deserialize, Default)]
pub struct DatabaseMaintenanceJob;

impl Job for DatabaseMaintenanceJob {
    const NAME: &'static str = "DatabaseMaintenanceJob";
    const QUEUE: &'static str = "default";
    const MAX_ATTEMPTS: i32 = 1;
    const TIMEOUT: Option<SignedDuration> = None;
}

impl CronJob for DatabaseMaintenanceJob {
    const SCHEDULE: &'static str = "0 3 * * SUN";
}

impl WorkerJob<AppState> for DatabaseMaintenanceJob {
    async fn execute(&self, state: AppState, job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let full = full_vacuum_due(job.run_at.to_jiff());
        tracing::info!(full, "starting database maintenance");

        let result = vacuum(&state.pool, full).await;
        let invalid_indexes = invalid_indexes(&state.pool).await;

        if result.is_err() || !invalid_indexes.is_empty() {
            let mailer = DatabaseMaintenanceMailerJob {
                error: result.as_ref().err().map(ToString::to_string),
                invalid_indexes,
            };

            if let Err(error) = enqueue_mail(mailer, &state.pool).await {
                tracing::error!(%error, "could not enqueue database maintenance mail");
            }
        }

        result?;

        tracing::info!(full, "database maintenance finished");

        Ok(())
    }
}

fn full_vacuum_due(scheduled_for: Timestamp) -> bool {
    scheduled_for.as_second().div_euclid(SECONDS_PER_WEEK) % 4 == 0
}

async fn vacuum(pool: &PgPool, full: bool) -> Result<(), sqlx::Error> {
    if full {
        sqlx::raw_sql("VACUUM FULL ANALYZE").execute(pool).await?;
    } else {
        sqlx::raw_sql("VACUUM ANALYZE").execute(pool).await?;
        sqlx::raw_sql("REINDEX DATABASE CONCURRENTLY").execute(pool).await?;
    }

    Ok(())
}

async fn invalid_indexes(pool: &PgPool) -> Vec<String> {
    let invalid = sqlx::query_scalar!(
        r#"SELECT indexrelid::regclass::text AS "name!" FROM pg_index WHERE NOT indisvalid ORDER BY 1"#
    )
    .fetch_all(pool)
    .await;

    match invalid {
        Ok(invalid) => {
            if !invalid.is_empty() {
                tracing::warn!(?invalid, "invalid indexes after database maintenance, they must be dropped manually");
            }

            invalid
        }

        Err(error) => {
            tracing::warn!(%error, "could not check for invalid indexes");
            Vec::new()
        }
    }
}

async fn enqueue_mail(mailer: DatabaseMaintenanceMailerJob, pool: &PgPool) -> Result<(), JobError> {
    let mut conn = pool.acquire().await?;
    cf_jobs::enqueue(mailer, EnqueueOpts::default(), &mut conn).await?;
    Ok(())
}
