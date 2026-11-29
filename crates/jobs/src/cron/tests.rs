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

use jiff::civil::date;
use jiff::{RoundMode, TimestampRound, Unit};
use pretty_assertions::assert_eq;
use serde::{Deserialize, Serialize};

use super::*;
use crate::{Model, WorkerError};

fn schedule(expr: &str) -> Schedule {
    parse_schedule(expr).expect("valid schedule")
}

fn utc(hour: i8, minute: i8, second: i8) -> Timestamp {
    date(2023, 1, 1)
        .at(hour, minute, second, 0)
        .in_tz("UTC")
        .unwrap()
        .timestamp()
}

#[test]
fn parse_schedule_accepts_valid_expressions() {
    for expr in ["0 3 * * *", "  0   3 * * *  ", "@hourly"] {
        assert!(parse_schedule(expr).is_ok(), "{expr:?} should be valid");
    }
}

#[test]
fn parse_schedule_rejects_invalid_expressions() {
    let err = parse_schedule("0 0 3 * * *").unwrap_err();
    assert!(matches!(err, JobError::CronFieldCount { got: 6 }));
    assert!(err.to_string().ends_with("drop the leading seconds field"), "{err}");

    let err = parse_schedule("0 3 * *").unwrap_err();
    assert!(matches!(err, JobError::CronFieldCount { got: 4 }));
    assert!(!err.to_string().contains("seconds"), "{err}");
}

#[test]
fn ticks_bounds_are_exclusive_start_inclusive_end() {
    let ticks = ticks(&schedule("* * * * *"), &TimeZone::UTC, utc(10, 0, 0), utc(10, 3, 0));

    assert_eq!(vec![utc(10, 1, 0), utc(10, 2, 0), utc(10, 3, 0)], ticks);
}

fn berlin_ticks_on(schedule: &Schedule, month: i8, day: i8) -> Vec<Timestamp> {
    let berlin = TimeZone::get("Europe/Berlin").unwrap();
    let start = date(2023, month, day)
        .at(0, 0, 0, 0)
        .to_zoned_datetime(berlin.clone())
        .unwrap();
    let end = date(2023, month, day)
        .at(23, 59, 0, 0)
        .to_zoned_datetime(berlin.clone())
        .unwrap();

    ticks(schedule, &berlin, start.timestamp(), end.timestamp())
}

#[test]
fn ticks_skip_dst_gap_and_repeat_in_fold() {
    let schedule = schedule("30 2 * * *");

    // 2023-03-26: 02:00 -> 03:00, there is no 02:30
    assert_eq!(Vec::<Timestamp>::new(), berlin_ticks_on(&schedule, 3, 26));

    // 2023-10-29: 03:00 -> 02:00, 02:30 happens twice (CEST and CET)
    let fold = berlin_ticks_on(&schedule, 10, 29);
    assert_eq!(2, fold.len());
    assert_eq!(SignedDuration::from_hours(1), fold[1].duration_since(fold[0]));
}

#[test]
fn last_due_tick_looks_back_one_hour() {
    let daily = schedule("0 3 * * *");

    assert_eq!(Some(utc(3, 0, 0)), last_due_tick(&daily, &utc(3, 59, 0).to_zoned_datetime(TimeZone::UTC)));
    assert_eq!(None, last_due_tick(&daily, &utc(4, 1, 0).to_zoned_datetime(TimeZone::UTC)));
    assert_eq!(
        Some(utc(10, 30, 0)),
        last_due_tick(&schedule("*/30 * * * *"), &utc(10, 59, 0).to_zoned_datetime(TimeZone::UTC))
    );
}

#[test]
fn next_wakeup_targets_earliest_tick_capped_at_max_sleep() {
    let now = utc(10, 0, 30).to_zoned_datetime(TimeZone::UTC);
    let daily = schedule("0 11 * * *");
    let every_minute = schedule("* * * * *");

    assert_eq!(
        Duration::from_secs(30) + Duration::try_from(TICK_EPSILON).unwrap(),
        next_wakeup([&daily, &every_minute].into_iter(), &now)
    );
    assert_eq!(MAX_SLEEP, next_wakeup([&daily].into_iter(), &now));
}

#[derive(Default, Serialize, Deserialize)]
struct EveryMinute {
    value: i32,
}

impl Job for EveryMinute {
    const NAME: &'static str = "EveryMinute";
    const QUEUE: &'static str = "cron";
}

impl CronJob for EveryMinute {
    const SCHEDULE: &'static str = "* * * * *";
}

impl WorkerJob<()> for EveryMinute {
    async fn execute(&self, _ctx: (), _job: &Model) -> Result<(), WorkerError> {
        Ok(())
    }
}

#[sqlx::test(migrator = "crate::tests::MIGRATOR")]
async fn tick_enqueues_due_job_once(pool: PgPool) {
    let mut jobs = JobRegistry::<()>::new();
    let mut registry = CronRegistry::new();
    registry.register::<EveryMinute, ()>(&mut jobs);

    // both ticks have to happen in the same minute
    if Timestamp::now().to_zoned_datetime(TimeZone::UTC).second() >= 55 {
        tokio::time::sleep(Duration::from_secs(6)).await;
    }

    let minute = Timestamp::now()
        .round(TimestampRound::new().smallest(Unit::Minute).mode(RoundMode::Trunc))
        .unwrap();

    tick(&pool, &registry).await.unwrap();
    tick(&pool, &registry).await.unwrap();

    let jobs: Vec<Model> = sqlx::query_as("SELECT * FROM jobs").fetch_all(&pool).await.unwrap();

    assert_eq!(1, jobs.len());
    assert_eq!("EveryMinute", jobs[0].job_name);
    assert_eq!("cron", jobs[0].queue);
    assert_eq!(serde_json::json!({ "value": 0 }), jobs[0].payload);
    assert_eq!(minute, jobs[0].run_at.to_jiff());
    assert_eq!(Some(EveryMinute::dedup_key(minute)), jobs[0].dedup_key);
}
