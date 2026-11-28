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

use std::time::Duration;

use cf_jobs::{EnqueueOpts, JobStatus};
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::ToSqlx;
use pretty_assertions::assert_eq;
use serde_json::json;
use sqlx::postgres::PgListener;
use sqlx::{Acquire, PgConnection, PgPool};

use super::{QUEUE, RecordJob, assert_close_to};

fn record(value: &str) -> RecordJob {
    RecordJob {
        value: value.to_owned(),
    }
}

fn run_at(offset: SignedDuration) -> EnqueueOpts {
    EnqueueOpts {
        run_at: Some((Timestamp::now() + offset).to_sqlx()),
        dedup_key: None,
    }
}

fn dedup(key: &str) -> EnqueueOpts {
    EnqueueOpts {
        run_at: None,
        dedup_key: Some(key.to_owned()),
    }
}

async fn enqueue(job: RecordJob, opts: EnqueueOpts, conn: &mut PgConnection) -> i64 {
    cf_jobs::enqueue(job, opts, conn)
        .await
        .unwrap()
        .expect("job should be enqueued")
        .id
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn enqueue_stores_job_with_job_settings(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();

    let job = cf_jobs::enqueue(record("hello"), EnqueueOpts::default(), &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert_eq!("RecordJob", job.job_name);
    assert_eq!(QUEUE, job.queue);
    assert_eq!(json!({ "value": "hello" }), job.payload);
    assert_eq!(3, job.max_attempts);
    assert_eq!(0, job.attempts);
    assert_eq!(JobStatus::Pending, job.status);
    assert_close_to(Timestamp::now(), job.run_at.to_jiff());
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn enqueue_dedups_by_key(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();

    assert!(
        cf_jobs::enqueue(record("a"), dedup("key"), &mut conn)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        cf_jobs::enqueue(record("b"), dedup("key"), &mut conn)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        cf_jobs::enqueue(record("c"), dedup("other"), &mut conn)
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn enqueue_notifies_only_immediately_due_jobs(pool: PgPool) {
    let mut listener = PgListener::connect_with(&pool).await.unwrap();
    listener.listen(&format!("jobs_{QUEUE}")).await.unwrap();
    let mut conn = pool.acquire().await.unwrap();

    enqueue(record("now"), EnqueueOpts::default(), &mut conn).await;
    tokio::time::timeout(Duration::from_secs(1), listener.recv())
        .await
        .expect("due job should notify")
        .unwrap();

    enqueue(record("later"), run_at(SignedDuration::from_hours(1)), &mut conn).await;
    assert!(
        tokio::time::timeout(Duration::from_millis(200), listener.recv())
            .await
            .is_err(),
        "future job should not notify"
    );
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn get_next_job_picks_earliest_due_job_of_queue(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();

    cf_jobs::enqueue_raw("RecordJob", "other", json!({ "value": "other" }), 3, EnqueueOpts::default(), &mut conn)
        .await
        .unwrap();
    enqueue(record("future"), run_at(SignedDuration::from_hours(1)), &mut conn).await;
    let second = enqueue(record("second"), run_at(SignedDuration::from_mins(-1)), &mut conn).await;
    let first = enqueue(record("first"), run_at(SignedDuration::from_mins(-2)), &mut conn).await;

    let job = cf_jobs::get_next_job(QUEUE, &mut conn).await.unwrap().unwrap();
    assert_eq!(first, job.id);
    assert_eq!(JobStatus::Running, job.status);
    assert_eq!(1, job.attempts);
    assert!(job.started_at.is_some());

    let job = cf_jobs::get_next_job(QUEUE, &mut conn).await.unwrap().unwrap();
    assert_eq!(second, job.id);

    assert!(cf_jobs::get_next_job(QUEUE, &mut conn).await.unwrap().is_none());
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn get_next_job_skips_locked_jobs(pool: PgPool) {
    let mut conn_a = pool.acquire().await.unwrap();
    let mut conn_b = pool.acquire().await.unwrap();
    enqueue(record("a"), run_at(SignedDuration::from_mins(-2)), &mut conn_a).await;
    enqueue(record("b"), run_at(SignedDuration::from_mins(-1)), &mut conn_a).await;

    let mut tx = conn_a.begin().await.unwrap();
    let locked = cf_jobs::get_next_job(QUEUE, &mut tx).await.unwrap().unwrap();

    let other = cf_jobs::get_next_job(QUEUE, &mut conn_b).await.unwrap().unwrap();
    assert_ne!(locked.id, other.id);

    tx.rollback().await.unwrap();
}

#[derive(Debug, Clone, Copy)]
enum Finish {
    Done,
    Failed,
    Retry,
    Release,
}

impl Finish {
    async fn apply(self, id: i64, conn: &mut PgConnection) -> bool {
        match self {
            Finish::Done => cf_jobs::mark_job_done(id, conn).await,
            Finish::Failed => cf_jobs::mark_job_failed(id, "failed", conn).await,
            Finish::Retry => cf_jobs::mark_job_retry(id, "retry", SignedDuration::from_mins(10), conn).await,
            Finish::Release => cf_jobs::release_job(id, conn).await,
        }
        .unwrap()
    }
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn finishing_requires_a_running_job(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();

    for finish in [Finish::Done, Finish::Failed, Finish::Retry, Finish::Release] {
        let id = enqueue(record("job"), EnqueueOpts::default(), &mut conn).await;

        assert!(!finish.apply(id, &mut conn).await, "{finish:?} on a pending job");

        cf_jobs::get_next_job(QUEUE, &mut conn).await.unwrap().unwrap();
        assert!(finish.apply(id, &mut conn).await, "{finish:?} on a running job");

        let job = cf_jobs::get_job(id, &mut conn).await.unwrap().unwrap();

        match finish {
            Finish::Done => {
                assert_eq!(JobStatus::Succeeded, job.status);
                assert!(job.finished_at.is_some());
            }

            Finish::Failed => {
                assert_eq!(JobStatus::Failed, job.status);
                assert!(job.finished_at.is_some());
                assert_eq!(vec!["failed".to_owned()], job.errors);
            }

            Finish::Retry => {
                assert_eq!(JobStatus::Pending, job.status);
                assert_eq!(vec!["retry".to_owned()], job.errors);
                assert_close_to(Timestamp::now() + SignedDuration::from_mins(10), job.run_at.to_jiff());
            }

            Finish::Release => {
                assert_eq!(JobStatus::Pending, job.status);
                assert_eq!(0, job.attempts);
            }
        }
    }
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn recover_interrupted_jobs_requeues_or_fails(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();

    let retryable = enqueue(record("retryable"), run_at(SignedDuration::from_mins(-2)), &mut conn).await;
    let exhausted = enqueue(record("exhausted"), run_at(SignedDuration::from_mins(-1)), &mut conn).await;
    cf_jobs::get_next_job(QUEUE, &mut conn).await.unwrap().unwrap();
    cf_jobs::get_next_job(QUEUE, &mut conn).await.unwrap().unwrap();
    let pending = enqueue(record("pending"), EnqueueOpts::default(), &mut conn).await;

    sqlx::query("UPDATE jobs SET attempts = max_attempts WHERE id = $1")
        .bind(exhausted)
        .execute(&mut *conn)
        .await
        .unwrap();

    assert_eq!(2, cf_jobs::recover_interrupted_jobs(&mut conn).await.unwrap());

    let interrupted = vec!["interrupted by restart".to_owned()];

    let job = cf_jobs::get_job(retryable, &mut conn).await.unwrap().unwrap();
    assert_eq!(JobStatus::Pending, job.status);
    assert_eq!(interrupted, job.errors);

    let job = cf_jobs::get_job(exhausted, &mut conn).await.unwrap().unwrap();
    assert_eq!(JobStatus::Failed, job.status);
    assert!(job.finished_at.is_some());
    assert_eq!(interrupted, job.errors);

    let job = cf_jobs::get_job(pending, &mut conn).await.unwrap().unwrap();
    assert_eq!(JobStatus::Pending, job.status);
    assert!(job.errors.is_empty());
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn is_queued_matches_open_jobs_by_payload_key(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();

    let id = cf_jobs::enqueue_raw("Mailer", QUEUE, json!({ "user_id": 7 }), 3, EnqueueOpts::default(), &mut conn)
        .await
        .unwrap()
        .unwrap()
        .id;

    assert!(cf_jobs::is_queued(7, "Mailer", "user_id", &mut conn).await.unwrap());
    assert!(!cf_jobs::is_queued(8, "Mailer", "user_id", &mut conn).await.unwrap());
    assert!(
        !cf_jobs::is_queued(7, "OtherMailer", "user_id", &mut conn)
            .await
            .unwrap()
    );

    cf_jobs::get_next_job(QUEUE, &mut conn).await.unwrap().unwrap();
    assert!(cf_jobs::is_queued(7, "Mailer", "user_id", &mut conn).await.unwrap());

    cf_jobs::mark_job_done(id, &mut conn).await.unwrap();
    assert!(!cf_jobs::is_queued(7, "Mailer", "user_id", &mut conn).await.unwrap());
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn enqueue_many_stores_all_jobs_in_order_and_notifies_once(pool: PgPool) {
    let mut listener = PgListener::connect_with(&pool).await.unwrap();
    listener.listen(&format!("jobs_{QUEUE}")).await.unwrap();
    let mut conn = pool.acquire().await.unwrap();

    let inserted = cf_jobs::enqueue_many([record("a"), record("b"), record("c")], &mut conn)
        .await
        .unwrap();

    tokio::time::timeout(Duration::from_secs(1), listener.recv())
        .await
        .expect("enqueued jobs should notify")
        .unwrap();

    let jobs: Vec<(String, String, serde_json::Value, i32, JobStatus)> =
        sqlx::query_as("SELECT job_name, queue, payload, max_attempts, status FROM jobs ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();

    let expected = ["a", "b", "c"]
        .into_iter()
        .map(|value| ("RecordJob".to_owned(), QUEUE.to_owned(), json!({ "value": value }), 3, JobStatus::Pending))
        .collect::<Vec<_>>();

    assert_eq!(3, inserted);
    assert_eq!(expected, jobs);
}

#[sqlx::test(migrator = "crate::MIGRATOR")]
async fn enqueue_many_without_jobs_inserts_nothing(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();

    let inserted = cf_jobs::enqueue_many(Vec::<RecordJob>::new(), &mut conn).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!((0, 0), (inserted, count));
}
