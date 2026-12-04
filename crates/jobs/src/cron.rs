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

use std::sync::Arc;
use std::time::Duration;

use croner::Cron as Schedule;
use croner::parser::{CronParser, Seconds};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use jiff_sqlx::ToSqlx;
use sqlx::PgPool;
use tokio_util::sync::CancellationToken;
use tracing::Instrument;

use crate::{EnqueueOpts, Job, JobError, JobRegistry, WorkerJob, enqueue_raw};

#[cfg(test)]
mod tests;

pub trait CronJob: Job + Default {
    const SCHEDULE: &'static str;

    fn payload() -> serde_json::Value {
        serde_json::to_value(Self::default()).expect("CronJob payload must be serializable")
    }

    fn dedup_key(scheduled_for: Timestamp) -> String {
        format!("cron:{}:{}", Self::NAME, scheduled_for.strftime("%Y-%m-%dT%H:%M"))
    }
}

struct CronEntry {
    job_name: &'static str,
    queue: &'static str,
    max_attempts: i32,
    schedule: Schedule,
    payload: serde_json::Value,
    dedup_key_fn: fn(Timestamp) -> String,
}

pub(crate) struct CronRegistry {
    entries: Vec<CronEntry>,
    timezone: TimeZone,
}

impl CronRegistry {
    pub(crate) fn new() -> Self {
        Self {
            entries: Vec::new(),
            timezone: TimeZone::UTC,
        }
    }

    pub(crate) fn set_timezone(&mut self, timezone: &str) -> Result<(), JobError> {
        self.timezone = TimeZone::get(timezone).map_err(|e| JobError::Timezone(timezone.to_owned(), e))?;
        Ok(())
    }

    pub(crate) fn register<C, Ctx>(&mut self, jobs: &mut JobRegistry<Ctx>)
    where
        C: CronJob + WorkerJob<Ctx>,
        Ctx: Clone + Send + Sync + 'static,
    {
        jobs.register::<C>();

        let schedule = parse_schedule(C::SCHEDULE)
            .unwrap_or_else(|e| panic!("invalid cron schedule for {}: {}: {e}", C::NAME, C::SCHEDULE));

        self.entries.push(CronEntry {
            job_name: C::NAME,
            queue: C::QUEUE,
            max_attempts: C::MAX_ATTEMPTS,
            schedule,
            payload: C::payload(),
            dedup_key_fn: C::dedup_key,
        });
    }
}

pub(crate) const STANDARD_FIELDS: usize = 5;

fn parse_schedule(expr: &str) -> Result<Schedule, JobError> {
    let expr = expr.trim();

    let parser = CronParser::builder().seconds(Seconds::Disallowed).build();

    if expr.starts_with('@') {
        return Ok(parser.parse(expr)?);
    }

    let fields: Vec<&str> = expr.split_whitespace().collect();

    if fields.len() != STANDARD_FIELDS {
        return Err(JobError::CronFieldCount { got: fields.len() });
    }

    Ok(parser.parse(&fields.join(" "))?)
}

const TICK_EPSILON: SignedDuration = SignedDuration::from_millis(50);
const MAX_SLEEP: Duration = Duration::from_secs(60);
const RETRY_BACKOFF: Duration = Duration::from_secs(5);
const MAX_BACKOFF: Duration = Duration::from_secs(60);
const MAX_DST_SHIFT: SignedDuration = SignedDuration::from_hours(3);

pub(crate) const MAX_LOOKBACK_SECS: u64 = 60 * 60;
const MAX_LOOKBACK: SignedDuration = SignedDuration::from_secs(MAX_LOOKBACK_SECS as i64);

pub(crate) async fn run_scheduler(pool: PgPool, registry: Arc<CronRegistry>, stop: CancellationToken) {
    if registry.entries.is_empty() {
        return;
    }

    let schedule_loop = async {
        let mut backoff = RETRY_BACKOFF;

        loop {
            let now = Timestamp::now().to_zoned_datetime(registry.timezone.clone());
            let schedules = registry.entries.iter().map(|entry| &entry.schedule);
            let deadline = tokio::time::Instant::now() + next_wakeup(schedules, &now);

            if tick(&pool, &registry)
                .instrument(tracing::info_span!("cron_tick"))
                .await
                .is_ok()
            {
                backoff = RETRY_BACKOFF;
                tokio::time::sleep_until(deadline).await;
            } else {
                tokio::time::sleep(backoff).await;
                backoff = next_backoff(backoff);
            }
        }
    };

    stop.run_until_cancelled(schedule_loop).await;
}

async fn tick(pool: &PgPool, registry: &CronRegistry) -> Result<(), JobError> {
    let now = Timestamp::now().to_zoned_datetime(registry.timezone.clone());

    let due: Vec<(&CronEntry, Timestamp)> = registry
        .entries
        .iter()
        .filter_map(|entry| Some((entry, last_due_tick(&entry.schedule, &now)?)))
        .collect();

    if due.is_empty() {
        return Ok(());
    }

    let mut conn = match pool.acquire().await {
        Ok(conn) => conn,

        Err(e) => {
            tracing::error!(error = %e, due = due.len(), "jobs: cron acquire conn failed");
            cf_telemetry::record_error("JobError::CronAcquire", &e.to_string());
            return Err(e.into());
        }
    };

    for (entry, scheduled_for) in due {
        let dedup_key = (entry.dedup_key_fn)(scheduled_for);
        let payload = entry.payload.clone();

        let opts = EnqueueOpts {
            run_at: Some(scheduled_for.to_sqlx()),
            dedup_key: Some(dedup_key.clone()),
        };

        match enqueue_raw(entry.job_name, entry.queue, payload, entry.max_attempts, opts, &mut conn).await {
            Ok(Some(job)) => tracing::info!(
                job_name = entry.job_name,
                job_id = job.id,
                dedup_key = %dedup_key,
                "jobs: cron enqueued"
            ),

            Ok(None) => tracing::debug!(
                job_name = entry.job_name,
                dedup_key = %dedup_key,
                "jobs: cron tick already enqueued"
            ),

            Err(e) if is_db_unreachable(&e) => {
                tracing::error!(error = %e, job_name = entry.job_name, "jobs: cron database unreachable");
                cf_telemetry::record_error("JobError::CronDbUnreachable", &e.to_string());
                return Err(e);
            }

            Err(e) => {
                tracing::error!(error = %e, job_name = entry.job_name, "jobs: cron enqueue failed");
                cf_telemetry::record_error("JobError::CronEnqueue", &e.to_string());
            }
        }
    }

    Ok(())
}

fn is_db_unreachable(error: &JobError) -> bool {
    matches!(
        error,
        JobError::Db(
            sqlx::Error::Io(_)
                | sqlx::Error::Tls(_)
                | sqlx::Error::Protocol(_)
                | sqlx::Error::Configuration(_)
                | sqlx::Error::PoolTimedOut
                | sqlx::Error::PoolClosed
                | sqlx::Error::WorkerCrashed
        )
    )
}

fn ticks(schedule: &Schedule, zone: &TimeZone, after: Timestamp, until: Timestamp) -> Vec<Timestamp> {
    let mut local = zone.to_datetime(after) - MAX_DST_SHIFT;
    let end = zone.to_datetime(until) + MAX_DST_SHIFT;
    let mut ticks = Vec::new();

    while let Ok(next) = schedule.find_next_occurrence(&local, false) {
        if next > end {
            break;
        }

        local = next;

        match zone.to_ambiguous_timestamp(next).offset() {
            AmbiguousOffset::Unambiguous { offset } => ticks.extend(offset.to_timestamp(next)),
            AmbiguousOffset::Gap { .. } => {}
            AmbiguousOffset::Fold { before, after } => {
                ticks.extend(before.to_timestamp(next));
                ticks.extend(after.to_timestamp(next));
            }
        }
    }

    ticks.retain(|tick| *tick > after && *tick <= until);
    ticks.sort();
    ticks
}

fn last_due_tick(schedule: &Schedule, now: &ZonedDateTime) -> Option<Timestamp> {
    let now_at = now.timestamp();
    ticks(schedule, now.time_zone(), now_at - MAX_LOOKBACK, now_at).pop()
}

fn next_backoff(current: Duration) -> Duration {
    (current * 2).min(MAX_BACKOFF)
}

fn next_wakeup<'a>(schedules: impl Iterator<Item = &'a Schedule>, now: &ZonedDateTime) -> Duration {
    let now_at = now.timestamp();
    let until = now_at + SignedDuration::try_from(MAX_SLEEP).unwrap_or(SignedDuration::ZERO);

    schedules
        .filter_map(|schedule| ticks(schedule, now.time_zone(), now_at, until).first().copied())
        .min()
        .and_then(|next| Duration::try_from(next.duration_since(now_at) + TICK_EPSILON).ok())
        .unwrap_or(MAX_SLEEP)
        .min(MAX_SLEEP)
}
