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

use std::sync::{Arc, Mutex};
use std::time::Duration;

use cf_jobs::{Job, Model, RetryPolicy, WorkerError, WorkerJob};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

mod prune;
mod queue;
mod worker;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

pub const QUEUE: &str = "test";

pub type Seen = Arc<Mutex<Vec<String>>>;

#[derive(Serialize, Deserialize)]
pub struct RecordJob {
    pub value: String,
}

impl Job for RecordJob {
    const NAME: &'static str = "RecordJob";
    const QUEUE: &'static str = QUEUE;
    const MAX_ATTEMPTS: i32 = 3;
}

impl WorkerJob<Seen> for RecordJob {
    async fn execute(&self, seen: Seen, _job: &Model) -> Result<(), WorkerError> {
        seen.lock().unwrap().push(self.value.clone());
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
pub struct AlwaysRetryJob;

impl Job for AlwaysRetryJob {
    const NAME: &'static str = "AlwaysRetryJob";
    const QUEUE: &'static str = QUEUE;
    const MAX_ATTEMPTS: i32 = 2;
    const RETRY_POLICY: RetryPolicy = RetryPolicy::from_secs(0);
}

impl WorkerJob<Seen> for AlwaysRetryJob {
    async fn execute(&self, _seen: Seen, _job: &Model) -> Result<(), WorkerError> {
        Err(WorkerError::Retry("try again".to_owned()))
    }
}

#[derive(Serialize, Deserialize)]
pub struct PanicJob;

impl Job for PanicJob {
    const NAME: &'static str = "PanicJob";
    const QUEUE: &'static str = QUEUE;
}

impl WorkerJob<Seen> for PanicJob {
    async fn execute(&self, _seen: Seen, _job: &Model) -> Result<(), WorkerError> {
        panic!("boom");
    }
}

#[derive(Serialize, Deserialize)]
pub struct SleepJob {
    pub millis: u64,
}

impl Job for SleepJob {
    const NAME: &'static str = "SleepJob";
    const QUEUE: &'static str = QUEUE;
    const TIMEOUT: Option<SignedDuration> = None;
}

impl WorkerJob<Seen> for SleepJob {
    async fn execute(&self, _seen: Seen, _job: &Model) -> Result<(), WorkerError> {
        tokio::time::sleep(Duration::from_millis(self.millis)).await;
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
pub struct TimeoutJob;

impl Job for TimeoutJob {
    const NAME: &'static str = "TimeoutJob";
    const QUEUE: &'static str = QUEUE;
    const MAX_ATTEMPTS: i32 = 1;
    const TIMEOUT: Option<SignedDuration> = Some(SignedDuration::from_millis(50));
}

impl WorkerJob<Seen> for TimeoutJob {
    async fn execute(&self, _seen: Seen, _job: &Model) -> Result<(), WorkerError> {
        tokio::time::sleep(Duration::from_secs(5)).await;
        Ok(())
    }
}

pub async fn wait_for(id: i64, done: impl Fn(&Model) -> bool, pool: &PgPool) -> Model {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);

    loop {
        let job = cf_jobs::get_job(id, &mut pool.acquire().await.unwrap())
            .await
            .unwrap()
            .expect("job should exist");

        if done(&job) {
            return job;
        }

        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for job {id}: {job:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

pub fn assert_close_to(expected: Timestamp, actual: Timestamp) {
    let diff = actual.duration_since(expected).abs();
    assert!(diff < SignedDuration::from_secs(5), "{actual} is not close to {expected}");
}
