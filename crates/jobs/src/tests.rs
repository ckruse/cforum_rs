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

use std::sync::atomic::{AtomicUsize, Ordering};

use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use pretty_assertions::assert_eq;

use super::*;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

fn model(attempts: i32, max_attempts: i32) -> Model {
    let now = Timestamp::now().to_sqlx();

    Model {
        id: 1,
        job_name: "TestJob".to_owned(),
        queue: "default".to_owned(),
        payload: serde_json::Value::Null,
        status: JobStatus::Running,
        attempts,
        max_attempts,
        run_at: now,
        started_at: Some(now),
        errors: Vec::new(),
        finished_at: None,
        dedup_key: None,
        inserted_at: now,
        updated_at: now,
    }
}

#[test]
fn job_result_for_maps_results_to_outcomes() {
    let policy = RetryPolicy::BackOff {
        base: SignedDuration::from_secs(10),
        max: SignedDuration::from_hours(1),
    };
    let custom = SignedDuration::from_secs(42);

    let succeeded = Ok(());
    let retry = Err(WorkerError::Retry("retry".to_owned()));
    let retry_in = Err(WorkerError::RetryIn("retry in".to_owned(), custom));
    let permanent = Err(WorkerError::Permanent("permanent".to_owned()));

    let job = model(2, 3);
    let last_try = model(3, 3);

    assert!(matches!(job_result_for(&succeeded, &job, policy, "w", 0), Outcome::Succeeded));
    assert!(matches!(
        job_result_for(&retry, &job, policy, "w", 0),
        Outcome::Retry("retry", delay) if delay == policy.delay(1)
    ));
    assert!(matches!(
        job_result_for(&retry_in, &job, policy, "w", 0),
        Outcome::Retry("retry in", delay) if delay == custom
    ));
    assert!(matches!(job_result_for(&retry, &last_try, policy, "w", 0), Outcome::Failed("retry")));
    assert!(matches!(job_result_for(&permanent, &job, policy, "w", 0), Outcome::Failed("permanent")));
}

fn permanent_message(result: JobResult) -> String {
    match result {
        Err(WorkerError::Permanent(msg)) => msg,
        other => panic!("expected a permanent error, got {other:?}"),
    }
}

#[tokio::test]
async fn join_result_reports_panics_and_aborts() {
    let str_panic = tokio::spawn(async { panic!("static message") }).await;
    let string_panic = tokio::spawn(async { panic!("formatted {}", 42) }).await;
    let other_panic = tokio::spawn(async { std::panic::panic_any(42) }).await;

    let pending = tokio::spawn(std::future::pending::<JobResult>());
    pending.abort();
    let aborted = pending.await;

    assert_eq!("job panicked: static message", permanent_message(join_result(str_panic)));
    assert_eq!("job panicked: formatted 42", permanent_message(join_result(string_panic)));
    assert_eq!("job panicked: <non-string panic>", permanent_message(join_result(other_panic)));
    assert!(permanent_message(join_result(aborted)).starts_with("job task aborted: "));
}

#[tokio::test]
async fn run_handler_handles_completion_timeout_and_abort() {
    let not_aborted = CancellationToken::new();

    let finished =
        run_handler(Box::pin(async { Err(WorkerError::Permanent("done".to_owned())) }), None, &not_aborted).await;
    assert!(matches!(finished, Some(Err(WorkerError::Permanent(msg))) if msg == "done"));

    let timed_out =
        run_handler(Box::pin(std::future::pending()), Some(SignedDuration::from_millis(20)), &not_aborted).await;
    assert!(matches!(timed_out, Some(Err(WorkerError::Retry(msg))) if msg.starts_with("job timed out")));

    let aborted = CancellationToken::new();
    aborted.cancel();
    assert!(
        run_handler(Box::pin(std::future::pending()), None, &aborted)
            .await
            .is_none()
    );
}

#[tokio::test]
async fn retry_with_delays_retries_until_success_or_exhaustion() {
    let delays = [std::time::Duration::from_millis(1); 3];

    let calls = AtomicUsize::new(0);
    let result = retry_with_delays(&delays, || async {
        let call = calls.fetch_add(1, Ordering::SeqCst) + 1;
        if call < 3 {
            Err(format!("failure {call}"))
        } else {
            Ok(call)
        }
    })
    .await;
    assert_eq!(Ok(3), result);

    let calls = AtomicUsize::new(0);
    let result: Result<(), String> = retry_with_delays(&delays, || async {
        let call = calls.fetch_add(1, Ordering::SeqCst) + 1;
        Err(format!("failure {call}"))
    })
    .await;
    assert_eq!(Err("failure 4".to_owned()), result);
}
