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

use cf_jobs::{EnqueueOpts, Job, JobStatus, Registry, WorkerHandle};
use jiff::{SignedDuration, Timestamp};
use pretty_assertions::assert_eq;
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;

use super::{AlwaysRetryJob, PanicJob, QUEUE, RecordJob, Seen, SleepJob, TimeoutJob, wait_for};

async fn start(pool: &PgPool, seen: Seen) -> WorkerHandle {
    Registry::new(pool.clone(), seen)
        .register::<RecordJob>()
        .register::<AlwaysRetryJob>()
        .register::<PanicJob>()
        .register::<SleepJob>()
        .register::<TimeoutJob>()
        .queue(QUEUE, 1)
        .start()
        .await
        .expect("registry should start")
}

async fn enqueue<J: Job + Serialize>(job: J, pool: &PgPool) -> i64 {
    cf_jobs::enqueue(job, EnqueueOpts::default(), &mut pool.acquire().await.unwrap())
        .await
        .unwrap()
        .unwrap()
        .id
}

fn is_finished(job: &cf_jobs::Model) -> bool {
    matches!(job.status, JobStatus::Succeeded | JobStatus::Failed)
}

const GRACE: SignedDuration = SignedDuration::from_secs(2);

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn runs_job_with_payload_and_context(pool: PgPool) {
    let seen = Seen::default();
    let handle = start(&pool, seen.clone()).await;

    let id = enqueue(
        RecordJob {
            value: "hello".to_owned(),
        },
        &pool,
    )
    .await;
    let job = wait_for(id, is_finished, &pool).await;
    handle.shutdown(GRACE).await;

    assert_eq!(JobStatus::Succeeded, job.status);
    assert_eq!(vec!["hello".to_owned()], *seen.lock().unwrap());
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn retries_until_max_attempts_then_fails(pool: PgPool) {
    let handle = start(&pool, Seen::default()).await;

    let id = enqueue(AlwaysRetryJob, &pool).await;
    let job = wait_for(id, is_finished, &pool).await;
    handle.shutdown(GRACE).await;

    assert_eq!(JobStatus::Failed, job.status);
    assert_eq!(2, job.attempts);
    assert_eq!(vec!["try again".to_owned(), "try again".to_owned()], job.errors);
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn start_recovers_interrupted_jobs(pool: PgPool) {
    let seen = Seen::default();
    let id = enqueue(
        RecordJob {
            value: "interrupted".to_owned(),
        },
        &pool,
    )
    .await;

    cf_jobs::get_next_job(QUEUE, &mut pool.acquire().await.unwrap())
        .await
        .unwrap()
        .unwrap();

    let handle = start(&pool, seen.clone()).await;
    let job = wait_for(id, is_finished, &pool).await;
    handle.shutdown(GRACE).await;

    assert_eq!(JobStatus::Succeeded, job.status);
    assert_eq!(vec!["interrupted by restart".to_owned()], job.errors);
    assert_eq!(vec!["interrupted".to_owned()], *seen.lock().unwrap());
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn job_timeout_is_enforced(pool: PgPool) {
    let handle = start(&pool, Seen::default()).await;

    let id = enqueue(TimeoutJob, &pool).await;
    let job = wait_for(id, is_finished, &pool).await;
    handle.shutdown(GRACE).await;

    assert_eq!(JobStatus::Failed, job.status);
    assert!(job.errors[0].starts_with("job timed out"), "{:?}", job.errors);
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn invalid_payload_fails_permanently(pool: PgPool) {
    let handle = start(&pool, Seen::default()).await;

    let id = cf_jobs::enqueue_raw(
        RecordJob::NAME,
        QUEUE,
        json!({ "unexpected": true }),
        RecordJob::MAX_ATTEMPTS,
        EnqueueOpts::default(),
        &mut pool.acquire().await.unwrap(),
    )
    .await
    .unwrap()
    .unwrap()
    .id;

    let job = wait_for(id, is_finished, &pool).await;
    handle.shutdown(GRACE).await;

    assert_eq!(JobStatus::Failed, job.status);
    assert_eq!(1, job.attempts);
    assert!(job.errors[0].contains("missing field `value`"), "{:?}", job.errors);
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn worker_survives_panicking_job(pool: PgPool) {
    let seen = Seen::default();
    let handle = start(&pool, seen.clone()).await;

    let panicking = enqueue(PanicJob, &pool).await;
    let panicked = wait_for(panicking, is_finished, &pool).await;

    let next = enqueue(
        RecordJob {
            value: "after panic".to_owned(),
        },
        &pool,
    )
    .await;
    let next = wait_for(next, is_finished, &pool).await;
    handle.shutdown(GRACE).await;

    assert_eq!(JobStatus::Failed, panicked.status);
    assert_eq!(vec!["job panicked: boom".to_owned()], panicked.errors);
    assert_eq!(JobStatus::Succeeded, next.status);
    assert_eq!(vec!["after panic".to_owned()], *seen.lock().unwrap());
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn unknown_job_is_retried_later(pool: PgPool) {
    let handle = start(&pool, Seen::default()).await;

    let id = cf_jobs::enqueue_raw(
        "UnknownJob",
        QUEUE,
        json!({}),
        5,
        EnqueueOpts::default(),
        &mut pool.acquire().await.unwrap(),
    )
    .await
    .unwrap()
    .unwrap()
    .id;

    let job = wait_for(id, |job| !job.errors.is_empty(), &pool).await;
    handle.shutdown(GRACE).await;

    assert_eq!(JobStatus::Pending, job.status);
    assert_eq!(1, job.attempts);
    assert_eq!(vec!["no handler registered for job 'UnknownJob'".to_owned()], job.errors);
    assert!(job.run_at.to_jiff() > Timestamp::now());
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn shutdown_waits_for_running_job_within_grace(pool: PgPool) {
    let handle = start(&pool, Seen::default()).await;

    let id = enqueue(SleepJob { millis: 200 }, &pool).await;
    wait_for(id, |job| job.status == JobStatus::Running, &pool).await;
    handle.shutdown(GRACE).await;

    let job = cf_jobs::get_job(id, &mut pool.acquire().await.unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(JobStatus::Succeeded, job.status);
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn shutdown_releases_job_after_grace(pool: PgPool) {
    let handle = start(&pool, Seen::default()).await;

    let id = enqueue(SleepJob { millis: 60_000 }, &pool).await;
    wait_for(id, |job| job.status == JobStatus::Running, &pool).await;
    handle.shutdown(SignedDuration::ZERO).await;

    let job = cf_jobs::get_job(id, &mut pool.acquire().await.unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(JobStatus::Pending, job.status);
    assert_eq!(0, job.attempts);
}
