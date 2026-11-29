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

use jiff::SignedDuration;
use sqlx::{PgConnection, PgPool};
use tokio_util::sync::CancellationToken;
use tracing::Instrument;

use crate::JobError;
use crate::cron::MAX_LOOKBACK_SECS;

#[cfg(test)]
mod tests;

pub const MIN_RETENTION: SignedDuration = SignedDuration::from_secs(2 * MAX_LOOKBACK_SECS as i64);

const DEFAULT_BATCH_SIZE: i64 = 1000;
const DEFAULT_MAX_BATCHES: u32 = 50;
const DEFAULT_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60 * 60);
const ONE_DAY: i64 = 24 * 60 * 60;

#[derive(Clone, Debug)]
pub struct PruneConfig {
    pub succeeded_after: Option<SignedDuration>,
    pub failed_after: Option<SignedDuration>,
    pub batch_size: i64,
    pub max_batches: u32,
    pub interval: std::time::Duration,
}

impl Default for PruneConfig {
    fn default() -> Self {
        Self {
            succeeded_after: Some(SignedDuration::from_secs(7 * ONE_DAY)),
            failed_after: Some(SignedDuration::from_secs(30 * ONE_DAY)),
            batch_size: DEFAULT_BATCH_SIZE,
            max_batches: DEFAULT_MAX_BATCHES,
            interval: DEFAULT_INTERVAL,
        }
    }
}

impl PruneConfig {
    fn normalized(&self) -> PruneConfig {
        PruneConfig {
            succeeded_after: self.succeeded_after.map(|d| d.max(MIN_RETENTION)),
            failed_after: self.failed_after.map(|d| d.max(MIN_RETENTION)),
            batch_size: if self.batch_size < 1 {
                DEFAULT_BATCH_SIZE
            } else {
                self.batch_size
            },
            max_batches: self.max_batches.max(1),
            interval: if self.interval.is_zero() {
                DEFAULT_INTERVAL
            } else {
                self.interval
            },
        }
    }

    fn warn_about_clamping(&self) {
        let entries = [
            ("succeeded_after", self.succeeded_after),
            ("failed_after", self.failed_after),
        ];

        for (field, retention) in entries {
            if let Some(retention) = retention
                && retention < MIN_RETENTION
            {
                tracing::warn!(
                    field,
                    retention_s = retention.as_secs(),
                    min_retention_s = MIN_RETENTION.as_secs(),
                    "jobs: retention below minimum; clamping"
                );
            }
        }

        if self.batch_size < 1 {
            tracing::warn!(
                batch_size = self.batch_size,
                default = DEFAULT_BATCH_SIZE,
                "jobs: batch_size must be positive; using default"
            );
        }

        if self.max_batches == 0 {
            tracing::warn!("jobs: max_batches must be at least 1");
        }

        if self.interval.is_zero() {
            tracing::warn!(
                default_s = DEFAULT_INTERVAL.as_secs(),
                "jobs: prune interval must be positive; using default"
            );
        }
    }
}

pub async fn prune_jobs(config: &PruneConfig, db: &mut PgConnection) -> Result<u64, JobError> {
    let config = config.normalized();
    let mut deleted = 0;

    for (status, retention) in [("succeeded", config.succeeded_after), ("failed", config.failed_after)] {
        let Some(retention) = retention else {
            continue;
        };

        deleted += prune_status(status, retention, &config, &mut *db).await?;
    }

    Ok(deleted)
}

async fn prune_status(
    status: &str,
    retention: SignedDuration,
    config: &PruneConfig,
    db: &mut PgConnection,
) -> Result<u64, JobError> {
    let retention_secs = retention.as_secs_f64();
    let mut deleted = 0;

    for _ in 0..config.max_batches {
        let res = sqlx::query!(
            r#"
            DELETE FROM jobs
            WHERE id IN (
                SELECT id
                FROM jobs
                WHERE
                    status = $1
                    AND finished_at < NOW() - make_interval(secs => $2)
                ORDER BY finished_at
                LIMIT $3
            )
            "#,
            status,
            retention_secs,
            config.batch_size
        )
        .execute(&mut *db)
        .await?;

        let affected = res.rows_affected();
        deleted += affected;

        if affected < config.batch_size as u64 {
            return Ok(deleted);
        }
    }

    tracing::warn!(
        status,
        deleted,
        max_batches = config.max_batches,
        "jobs: prune hit batch limit; remaining rows deferred to next run"
    );

    Ok(deleted)
}

pub(crate) async fn run_pruner(pool: PgPool, config: PruneConfig, stop: CancellationToken) {
    if config.succeeded_after.is_none() && config.failed_after.is_none() {
        return;
    }

    config.warn_about_clamping();
    let config = config.normalized();

    let prune_loop = async {
        let mut tick = tokio::time::interval(config.interval);

        loop {
            tick.tick().await;
            prune_tick(&pool, &config)
                .instrument(tracing::info_span!("prune_tick"))
                .await;
        }
    };

    stop.run_until_cancelled(prune_loop).await;
}

async fn prune_tick(pool: &PgPool, config: &PruneConfig) {
    match pool.acquire().await {
        Ok(mut conn) => match prune_jobs(config, &mut conn).await {
            Ok(n) if n > 0 => tracing::info!(pruned = n, "jobs: pruned old jobs"),
            Ok(_) => {}

            Err(e) => {
                tracing::error!(error = %e, "jobs: prune_jobs failed");
                cf_telemetry::record_error("JobError::Prune", &e.to_string());
            }
        },

        Err(e) => {
            tracing::error!(error = %e, "jobs: failed to acquire conn for prune");
            cf_telemetry::record_error("JobError::PruneAcquire", &e.to_string());
        }
    }
}
