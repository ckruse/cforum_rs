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

use cf_jobs::pruner::{self, MIN_RETENTION, PruneConfig};
use cf_jobs::{EnqueueOpts, JobStatus};
use jiff::SignedDuration;
use pretty_assertions::assert_eq;
use serde_json::json;
use sqlx::PgPool;

use super::QUEUE;

async fn job(status: JobStatus, finished_ago: Option<SignedDuration>, pool: &PgPool) -> i64 {
    let mut conn = pool.acquire().await.unwrap();
    let id = cf_jobs::enqueue_raw("PruneJob", QUEUE, json!({}), 1, EnqueueOpts::default(), &mut conn)
        .await
        .unwrap()
        .unwrap()
        .id;

    sqlx::query("UPDATE jobs SET status = $2, finished_at = NOW() - make_interval(secs => $3) WHERE id = $1")
        .bind(id)
        .bind(status)
        .bind(finished_ago.map(|d| d.as_secs_f64()))
        .execute(&mut *conn)
        .await
        .unwrap();

    id
}

async fn remaining(pool: &PgPool) -> Vec<i64> {
    sqlx::query_scalar("SELECT id FROM jobs ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

fn config(failed_after: Option<SignedDuration>) -> PruneConfig {
    PruneConfig {
        succeeded_after: Some(MIN_RETENTION),
        failed_after,
        batch_size: 1000,
        max_batches: 50,
        interval: std::time::Duration::from_secs(60 * 60),
    }
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn prunes_only_finished_jobs_past_retention(pool: PgPool) {
    let old = Some(MIN_RETENTION + SignedDuration::from_hours(1));
    let fresh = Some(MIN_RETENTION - SignedDuration::from_hours(1));

    job(JobStatus::Succeeded, old, &pool).await;
    let fresh_succeeded = job(JobStatus::Succeeded, fresh, &pool).await;
    let old_failed = job(JobStatus::Failed, old, &pool).await;
    let fresh_failed = job(JobStatus::Failed, fresh, &pool).await;
    let pending = job(JobStatus::Pending, None, &pool).await;
    let running = job(JobStatus::Running, None, &pool).await;

    let mut conn = pool.acquire().await.unwrap();

    assert_eq!(1, pruner::prune_jobs(&config(None), &mut conn).await.unwrap());
    assert_eq!(vec![fresh_succeeded, old_failed, fresh_failed, pending, running], remaining(&pool).await);

    assert_eq!(
        1,
        pruner::prune_jobs(&config(Some(MIN_RETENTION)), &mut conn)
            .await
            .unwrap()
    );
    assert_eq!(vec![fresh_succeeded, fresh_failed, pending, running], remaining(&pool).await);
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn prune_stops_after_max_batches(pool: PgPool) {
    let old = Some(MIN_RETENTION + SignedDuration::from_hours(1));
    job(JobStatus::Succeeded, old, &pool).await;
    job(JobStatus::Succeeded, old, &pool).await;
    let last = job(JobStatus::Succeeded, old, &pool).await;

    let config = PruneConfig {
        batch_size: 1,
        max_batches: 2,
        ..config(None)
    };

    let mut conn = pool.acquire().await.unwrap();
    assert_eq!(2, pruner::prune_jobs(&config, &mut conn).await.unwrap());
    assert_eq!(vec![last], remaining(&pool).await);
}
