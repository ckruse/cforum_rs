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
use jiff_sqlx::Timestamp;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

#[derive(Debug, thiserror::Error)]
pub enum JobError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("expected 5 fields (minute hour day-of-month month day-of-week), got {got}{}", field_count_hint(*got))]
    CronFieldCount { got: usize },

    #[error("cron expression error: {0}")]
    CronExpression(#[from] croner::errors::CronError),

    #[error("invalid timezone {0}: {1}")]
    Timezone(String, jiff::Error),
}

fn field_count_hint(got: usize) -> &'static str {
    if got == 6 || got == 7 {
        ", drop the leading seconds field"
    } else {
        ""
    }
}

#[derive(thiserror::Error, Debug, Clone)]
pub enum WorkerError {
    #[error("Temporary error, retry job: {0}")]
    Retry(String),

    #[error("Temporary error, retry job in {1:?}: {0}")]
    RetryIn(String, SignedDuration),

    #[error("permanent error: {0}")]
    Permanent(String),
}

impl From<sqlx::Error> for WorkerError {
    fn from(error: sqlx::Error) -> Self {
        WorkerError::Retry(error.to_string())
    }
}

impl From<JobError> for WorkerError {
    fn from(error: JobError) -> Self {
        WorkerError::Retry(error.to_string())
    }
}

impl WorkerError {
    pub(crate) fn message(&self) -> &str {
        match self {
            WorkerError::Retry(msg) => msg,
            WorkerError::RetryIn(msg, _) => msg,
            WorkerError::Permanent(msg) => msg,
        }
    }

    pub(crate) fn retry_in(&self, policy: RetryPolicy, attempts: i32) -> Option<SignedDuration> {
        match self {
            WorkerError::Retry(_) => Some(policy.delay(attempts)),
            WorkerError::RetryIn(_, delay) => Some(*delay),
            WorkerError::Permanent(_) => None,
        }
    }
}

pub type JobResult = Result<(), WorkerError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryPolicy {
    Fixed(SignedDuration),
    BackOff { base: SignedDuration, max: SignedDuration },
}

pub const DEFAULT_RETRY_POLICY: RetryPolicy = RetryPolicy::BackOff {
    base: SignedDuration::from_secs(60),
    max: SignedDuration::from_mins(1024),
};

const MAX_SHIFT: i32 = 30;

impl Default for RetryPolicy {
    fn default() -> Self {
        DEFAULT_RETRY_POLICY
    }
}

impl RetryPolicy {
    pub const fn from_secs(secs: i64) -> Self {
        Self::Fixed(SignedDuration::from_secs(secs))
    }

    pub const fn from_mins(mins: i64) -> Self {
        Self::Fixed(SignedDuration::from_secs(mins.saturating_mul(60)))
    }

    pub fn delay(&self, attempts: i32) -> SignedDuration {
        match *self {
            Self::Fixed(delay) => delay,

            Self::BackOff { base, max } => {
                let shift = attempts.clamp(0, MAX_SHIFT) as u32;
                base.checked_mul(2i32.pow(shift)).unwrap_or(max).min(max)
            }
        }
    }
}

pub trait Job: Serialize + DeserializeOwned + Send + Sync + 'static {
    const NAME: &'static str;
    const QUEUE: &'static str;
    const MAX_ATTEMPTS: i32 = 5;
    const RETRY_POLICY: RetryPolicy = DEFAULT_RETRY_POLICY;
    const TIMEOUT: Option<SignedDuration> = Some(SignedDuration::from_mins(15));
}

pub trait WorkerJob<Ctx>: Job {
    fn execute(&self, ctx: Ctx, job: &Model) -> impl Future<Output = Result<(), WorkerError>> + Send;
}

#[derive(Default, Clone, Debug)]
pub struct EnqueueOpts {
    pub run_at: Option<Timestamp>,
    pub dedup_key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[sqlx(type_name = "varchar", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
}

#[derive(Debug, sqlx::FromRow, Serialize, Deserialize, Clone)]
pub struct Model {
    pub id: i64,
    pub job_name: String,
    pub queue: String,
    pub payload: serde_json::Value,
    pub status: JobStatus,
    pub attempts: i32,
    pub max_attempts: i32,
    pub run_at: Timestamp,
    pub started_at: Option<Timestamp>,
    pub errors: Vec<String>,
    pub finished_at: Option<Timestamp>,
    pub dedup_key: Option<String>,
    pub inserted_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Model {
    pub fn is_last_try(&self) -> bool {
        self.attempts >= self.max_attempts
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Outcome<'a> {
    Succeeded,
    Failed(&'a str),
    Retry(&'a str, SignedDuration),
    Released,
}
