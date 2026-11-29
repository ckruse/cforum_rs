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

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;

use jiff::SignedDuration;
use sqlx::postgres::PgListener;
use sqlx::{Connection, PgConnection, PgPool};
use tokio::sync::Notify;
use tokio::task::{JoinError, JoinHandle};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tracing::Instrument;

pub mod cron;
pub mod pruner;
mod registry;
mod types;

#[cfg(test)]
mod tests;

pub use cron::CronJob;
pub use pruner::PruneConfig;
pub use registry::Registry;
pub use types::*;

const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);
const LISTENER_RECONNECT_BACKOFF_TIME: std::time::Duration = std::time::Duration::from_secs(1);
const ABORT_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
const FINALIZE_RETRY_DELAYS: [std::time::Duration; 4] = [
    std::time::Duration::from_secs(1),
    std::time::Duration::from_secs(2),
    std::time::Duration::from_secs(4),
    std::time::Duration::from_secs(8),
];

pub async fn enqueue<J: Job>(job: J, opts: EnqueueOpts, db: &mut PgConnection) -> Result<Option<Model>, JobError> {
    let payload = serde_json::to_value(&job)?;
    enqueue_raw(J::NAME, J::QUEUE, payload, J::MAX_ATTEMPTS, opts, db).await
}

pub async fn enqueue_raw(
    job_name: &str,
    queue: &str,
    payload: serde_json::Value,
    max_attempts: i32,
    opts: EnqueueOpts,
    db: &mut PgConnection,
) -> Result<Option<Model>, JobError> {
    let mut tx = db.begin().await?;

    let inserted = sqlx::query_as!(
        Model,
        r#"
        INSERT INTO jobs (inserted_at, updated_at, job_name, queue, payload, max_attempts, run_at, dedup_key)
        VALUES (NOW(), NOW(), $1, $2, $3, $4, COALESCE($5, NOW()), $6)
        ON CONFLICT DO NOTHING
        RETURNING *
        "#,
        job_name,
        queue,
        payload,
        max_attempts,
        opts.run_at,
        opts.dedup_key
    )
    .fetch_optional(&mut *tx)
    .await?;

    if inserted.as_ref().is_some_and(|j| j.run_at <= j.inserted_at) {
        sqlx::query!("SELECT pg_notify($1, '')", broadcast_channel(queue))
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;

    Ok(inserted)
}

pub async fn enqueue_many<J: Job>(jobs: impl IntoIterator<Item = J>, db: &mut PgConnection) -> Result<u64, JobError> {
    let payloads = jobs
        .into_iter()
        .map(|job| serde_json::to_value(&job))
        .collect::<Result<Vec<_>, _>>()?;

    if payloads.is_empty() {
        return Ok(0);
    }

    let inserted = sqlx::query(
        r#"
        INSERT INTO jobs (inserted_at, updated_at, job_name, queue, payload, max_attempts, run_at)
        SELECT NOW(), NOW(), $1, $2, t.payload, $3, NOW()
        FROM unnest($4::jsonb[]) WITH ORDINALITY AS t(payload, n)
        ORDER BY t.n
        "#,
    )
    .bind(J::NAME)
    .bind(J::QUEUE)
    .bind(J::MAX_ATTEMPTS)
    .bind(&payloads)
    .execute(&mut *db)
    .await?
    .rows_affected();

    sqlx::query("SELECT pg_notify($1, '')")
        .bind(broadcast_channel(J::QUEUE))
        .execute(&mut *db)
        .await?;

    Ok(inserted)
}

pub async fn is_queued(id: i64, job_name: &str, key: &str, db: &mut PgConnection) -> Result<bool, JobError> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS (
            SELECT 1
            FROM jobs
            WHERE
                job_name = $2
                AND payload ->> $3 = $1::bigint::text
                AND status IN ('pending', 'running')
        ) AS "exists!"
        "#,
        id,
        job_name,
        key
    )
    .fetch_one(db)
    .await
    .map_err(JobError::from)
}

pub async fn get_job(id: i64, db: &mut PgConnection) -> Result<Option<Model>, JobError> {
    sqlx::query_as!(Model, "SELECT * FROM jobs WHERE id = $1", id)
        .fetch_optional(db)
        .await
        .map_err(JobError::from)
}

pub async fn get_next_job(queue: &str, db: &mut PgConnection) -> Result<Option<Model>, JobError> {
    sqlx::query_as!(
        Model,
        r#"
        UPDATE jobs
        SET
            status = 'running',
            started_at = NOW(),
            attempts = attempts + 1,
            updated_at = NOW()
        WHERE id = (
            SELECT id FROM jobs
            WHERE status = 'pending' AND queue = $1 AND run_at <= NOW()
            ORDER BY run_at
            FOR UPDATE SKIP LOCKED
            LIMIT 1
        )
        RETURNING *
        "#,
        queue
    )
    .fetch_optional(db)
    .await
    .map_err(JobError::from)
}

pub async fn mark_job_done(id: i64, db: &mut PgConnection) -> Result<bool, JobError> {
    let res = sqlx::query!(
        r#"
        UPDATE jobs
        SET
            status = 'succeeded',
            finished_at = NOW(),
            updated_at = NOW()
        WHERE
            id = $1
            AND status = 'running'
        "#,
        id
    )
    .execute(db)
    .await?;

    Ok(res.rows_affected() > 0)
}

pub async fn mark_job_failed(id: i64, error: &str, db: &mut PgConnection) -> Result<bool, JobError> {
    let res = sqlx::query!(
        r#"
        UPDATE jobs
        SET
            status = 'failed',
            finished_at = NOW(),
            errors = array_append(errors, $1),
            updated_at = NOW()
        WHERE
            id = $2
            AND status = 'running'
        "#,
        error,
        id
    )
    .execute(db)
    .await?;

    Ok(res.rows_affected() > 0)
}

pub async fn mark_job_retry(
    id: i64,
    error: &str,
    retry_in: SignedDuration,
    db: &mut PgConnection,
) -> Result<bool, JobError> {
    let res = sqlx::query!(
        r#"
        UPDATE jobs
        SET
            status = 'pending',
            errors = array_append(errors, $1),
            run_at = NOW() + make_interval(secs => $2),
            updated_at = NOW()
        WHERE
            id = $3
            AND status = 'running'
        "#,
        error,
        retry_in.as_secs_f64(),
        id
    )
    .execute(db)
    .await?;

    Ok(res.rows_affected() > 0)
}

pub async fn update_payload<J: Job>(id: i64, job: &J, db: &mut PgConnection) -> Result<bool, JobError> {
    let payload = serde_json::to_value(job)?;

    let res = sqlx::query!(
        r#"
        UPDATE jobs
        SET
            payload = $1,
            updated_at = NOW()
        WHERE
            id = $2
            AND status = 'running'
        "#,
        payload,
        id
    )
    .execute(db)
    .await?;

    Ok(res.rows_affected() > 0)
}

pub async fn release_job(id: i64, db: &mut PgConnection) -> Result<bool, JobError> {
    let res = sqlx::query!(
        r#"
        UPDATE jobs
        SET
            status = 'pending',
            attempts = attempts - 1,
            updated_at = NOW()
        WHERE
            id = $1
            AND status = 'running'
        "#,
        id
    )
    .execute(db)
    .await?;

    Ok(res.rows_affected() > 0)
}

pub async fn recover_interrupted_jobs(db: &mut PgConnection) -> Result<u64, JobError> {
    let res = sqlx::query!(
        r#"
        UPDATE jobs
        SET
            status = CASE WHEN attempts >= max_attempts THEN 'failed' ELSE 'pending' END,
            finished_at = CASE WHEN attempts >= max_attempts THEN NOW() ELSE finished_at END,
            errors = array_append(errors, 'interrupted by restart'),
            updated_at = NOW()
        WHERE status = 'running'
        "#
    )
    .execute(db)
    .await?;

    Ok(res.rows_affected())
}

type HandlerFut = Pin<Box<dyn Future<Output = Result<(), WorkerError>> + Send>>;
type ErasedHandler<Ctx> = Arc<dyn Fn(serde_json::Value, Ctx, Model) -> HandlerFut + Send + Sync>;

struct Registration<Ctx> {
    handler: ErasedHandler<Ctx>,
    retry_policy: RetryPolicy,
    timeout: Option<SignedDuration>,
}

pub(crate) struct JobRegistry<Ctx> {
    handlers: HashMap<&'static str, Registration<Ctx>>,
}

impl<Ctx> Default for JobRegistry<Ctx> {
    fn default() -> Self {
        Self {
            handlers: HashMap::new(),
        }
    }
}

impl<Ctx: Clone + Send + Sync + 'static> JobRegistry<Ctx> {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn register<J: WorkerJob<Ctx>>(&mut self) {
        assert!(!self.handlers.contains_key(J::NAME), "job {} is already registered", J::NAME);

        let handler: ErasedHandler<Ctx> = Arc::new(|payload, ctx, job| {
            Box::pin(async move {
                let parsed: J = serde_json::from_value(payload).map_err(|e| WorkerError::Permanent(e.to_string()))?;
                parsed.execute(ctx, &job).await
            })
        });

        self.handlers.insert(
            J::NAME,
            Registration {
                handler,
                retry_policy: J::RETRY_POLICY,
                timeout: J::TIMEOUT,
            },
        );
    }

    fn get(&self, job_name: &str) -> Option<&Registration<Ctx>> {
        self.handlers.get(job_name)
    }
}

#[derive(Debug)]
pub struct WorkerHandle {
    stop: CancellationToken,
    abort: CancellationToken,
    tracker: TaskTracker,
}

impl WorkerHandle {
    pub(crate) fn spawn_scheduler(&self, pool: PgPool, registry: Arc<cron::CronRegistry>) {
        self.tracker
            .spawn(cron::run_scheduler(pool, registry, self.stop.clone()));
    }

    pub(crate) fn spawn_pruner(&self, pool: PgPool, config: pruner::PruneConfig) {
        self.tracker.spawn(pruner::run_pruner(pool, config, self.stop.clone()));
    }

    pub async fn shutdown(self, grace: SignedDuration) {
        self.stop.cancel();
        self.tracker.close();

        if tokio::time::timeout(to_std(grace), self.tracker.wait()).await.is_err() {
            tracing::warn!("jobs: shutdown grace period expired; aborting running jobs");
            self.abort.cancel();
            self.tracker.wait().await;
        }
    }
}

pub(crate) async fn spawn_workers<Ctx: Clone + Send + Sync + 'static>(
    ctx: Ctx,
    registry: Arc<JobRegistry<Ctx>>,
    queues: &[(&'static str, usize)],
    pool: PgPool,
) -> Result<WorkerHandle, JobError> {
    let recovered = recover_interrupted_jobs(&mut *pool.acquire().await?).await?;

    if recovered > 0 {
        tracing::warn!(recovered, "jobs: recovered jobs interrupted by restart");
    }

    let stop_token = CancellationToken::new();
    let abort_token = CancellationToken::new();
    let tracker = TaskTracker::new();

    let wakeups: HashMap<&'static str, Arc<Notify>> = queues
        .iter()
        .map(|&(queue, _)| (queue, Arc::new(Notify::new())))
        .collect();

    let workers: usize = queues.iter().map(|&(_, n)| n).sum();
    let max_connections = pool.options().get_max_connections() as usize;

    if max_connections <= wakeups.len() + workers {
        tracing::error!(
            max_connections,
            listeners = wakeups.len(),
            workers,
            "jobs: connection pool is too small for the number of listeners and workers"
        );
    }

    for (&queue, wakeup) in &wakeups {
        tracker.spawn(run_listener(queue, pool.clone(), wakeup.clone(), stop_token.clone()));
    }

    for &(queue, n) in queues {
        for i in 0..n {
            let worker = Worker {
                id: format!("{queue}-{i}"),
                queue,
                pool: pool.clone(),
                ctx: ctx.clone(),
                registry: registry.clone(),
                abort: abort_token.clone(),
            };

            tracker.spawn(worker.run(wakeups[queue].clone(), stop_token.clone()));
        }
    }

    Ok(WorkerHandle {
        stop: stop_token,
        abort: abort_token,
        tracker,
    })
}

fn to_std(duration: SignedDuration) -> std::time::Duration {
    duration.try_into().unwrap_or(std::time::Duration::ZERO)
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic>".to_string()
    }
}

async fn write_outcome(pool: &PgPool, job_id: i64, outcome: Outcome<'_>) -> Result<bool, JobError> {
    let mut conn = pool.acquire().await?;

    match outcome {
        Outcome::Succeeded => mark_job_done(job_id, &mut conn).await,
        Outcome::Failed(msg) => mark_job_failed(job_id, msg, &mut conn).await,
        Outcome::Retry(msg, retry_in) => mark_job_retry(job_id, msg, retry_in, &mut conn).await,
        Outcome::Released => release_job(job_id, &mut conn).await,
    }
}

async fn retry_with_delays<T, E, Fut>(delays: &[std::time::Duration], mut op: impl FnMut() -> Fut) -> Result<T, E>
where
    E: std::fmt::Display,
    Fut: Future<Output = Result<T, E>>,
{
    let mut delays = delays.iter();

    loop {
        let err = match op().await {
            Ok(value) => return Ok(value),
            Err(err) => err,
        };

        let Some(delay) = delays.next() else {
            return Err(err);
        };

        tracing::warn!(error = %err, retry_in = ?delay, "jobs: operation failed; retrying");
        tokio::time::sleep(*delay).await;
    }
}

fn job_result_for<'a>(
    result: &'a Result<(), WorkerError>,
    job: &Model,
    retry_policy: RetryPolicy,
    worker_id: &str,
    duration_ms: u64,
) -> Outcome<'a> {
    let job_id = job.id;
    let job_name = job.job_name.as_str();
    let attempt = job.attempts;

    let Err(err) = result else {
        tracing::info!(
            worker = %worker_id,
            job_id,
            job_name = %job_name,
            attempt,
            duration_ms,
            "jobs: succeeded"
        );

        return Outcome::Succeeded;
    };

    let msg = err.message();

    match err.retry_in(retry_policy, attempt - 1) {
        Some(retry_in) if !job.is_last_try() => {
            tracing::warn!(
                worker = %worker_id,
                job_id,
                job_name = %job_name,
                attempt,
                duration_ms,
                retry_in_s = retry_in.as_secs(),
                error = %msg,
                "jobs: retrying"
            );

            Outcome::Retry(msg, retry_in)
        }

        Some(_) => {
            tracing::error!(
                worker = %worker_id,
                job_id,
                job_name = %job_name,
                attempt,
                duration_ms,
                error = %msg,
                "jobs: retries exhausted"
            );

            cf_telemetry::record_error("JobError::RetriesExhausted", msg);

            Outcome::Failed(msg)
        }

        None => {
            tracing::error!(
                worker = %worker_id,
                job_id,
                job_name = %job_name,
                attempt,
                duration_ms,
                error = %msg,
                "jobs: permanent failure"
            );

            cf_telemetry::record_error("JobError::Permanent", msg);

            Outcome::Failed(msg)
        }
    }
}

fn join_result(result: Result<JobResult, JoinError>) -> JobResult {
    match result {
        Ok(r) => r,

        Err(e) if e.is_panic() => {
            let msg = panic_message(e.into_panic());
            Err(WorkerError::Permanent(format!("job panicked: {msg}")))
        }

        Err(e) => Err(WorkerError::Permanent(format!("job task aborted: {e}"))),
    }
}

async fn abort_task(mut join: JoinHandle<JobResult>) -> Option<JobResult> {
    join.abort();

    match tokio::time::timeout(ABORT_WAIT, &mut join).await {
        Ok(Err(e)) if e.is_cancelled() => None,
        Ok(result) => Some(join_result(result)),

        Err(_) => {
            tracing::warn!("jobs: job didn't stop after abort; is it blocking?");
            None
        }
    }
}

async fn run_handler(
    handler: HandlerFut,
    timeout: Option<SignedDuration>,
    abort: &CancellationToken,
) -> Option<JobResult> {
    let mut join = tokio::spawn(handler.in_current_span());

    let expired = async {
        match timeout {
            Some(timeout) => tokio::time::sleep(to_std(timeout)).await,
            None => std::future::pending().await,
        }
    };

    tokio::select! {
        biased;

        result = &mut join => Some(join_result(result)),

        _ = expired => Some(abort_task(join).await.unwrap_or_else(|| {
            Err(WorkerError::Retry(format!("job timed out after {timeout:?}")))
        })),

        _ = abort.cancelled() => abort_task(join).await,
    }
}

struct Worker<Ctx> {
    id: String,
    queue: &'static str,
    pool: PgPool,
    ctx: Ctx,
    registry: Arc<JobRegistry<Ctx>>,
    abort: CancellationToken,
}

impl<Ctx: Clone + Send + Sync + 'static> Worker<Ctx> {
    async fn run(self, wakeup: Arc<Notify>, stop: CancellationToken) {
        while !stop.is_cancelled() {
            let notified = wakeup.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            while !stop.is_cancelled() {
                match pickup_a_job(&self.pool, self.queue).await {
                    Ok(Some(job)) => self.process_job(job).await,
                    Ok(None) => break,

                    Err(e) => {
                        tracing::error!(worker = %self.id, error = %e, "jobs: pickup failed");
                        sleep_unless_stopped(LISTENER_RECONNECT_BACKOFF_TIME, &stop).await;
                        break;
                    }
                }
            }

            tokio::select! {
                _ = stop.cancelled() => {}
                _ = notified => {}
                _ = tokio::time::sleep(POLL_INTERVAL) => {}
            }
        }
    }

    async fn process_job(&self, job: Model) {
        let span = tracing::info_span!(
            "job",
            otel.name = %job.job_name,
            job_id = job.id,
            job_name = %job.job_name,
            queue = %self.queue,
            attempt = job.attempts,
        );

        self.run_job(job).instrument(span).await;
    }

    async fn run_job(&self, job: Model) {
        let (handler, retry_policy, timeout) = match self.registry.get(&job.job_name) {
            Some(reg) => (reg.handler.clone(), reg.retry_policy, reg.timeout),

            None => {
                let result = Err(WorkerError::Retry(format!("no handler registered for job '{}'", job.job_name)));
                let outcome = job_result_for(&result, &job, DEFAULT_RETRY_POLICY, &self.id, 0);

                if let Err(e) = self.finalize(job.id, outcome).await {
                    tracing::error!(error = %e, job_id = job.id, "jobs: finalize failed");
                }

                return;
            }
        };

        let started = std::time::Instant::now();

        tracing::info!(
            worker = %self.id,
            job_id = job.id,
            job_name = %job.job_name,
            queue = %self.queue,
            attempt = job.attempts,
            "jobs: starting"
        );

        let run = run_handler(handler(job.payload.clone(), self.ctx.clone(), job.clone()), timeout, &self.abort).await;
        let duration_ms = started.elapsed().as_millis() as u64;

        let outcome = match &run {
            Some(result) => job_result_for(result, &job, retry_policy, &self.id, duration_ms),

            None => {
                tracing::warn!(
                    worker = %self.id,
                    job_id = job.id,
                    job_name = %job.job_name,
                    duration_ms,
                    "jobs: aborted by shutdown; releasing"
                );

                Outcome::Released
            }
        };

        if let Err(e) = self.finalize(job.id, outcome).await {
            tracing::error!(error = %e, job_id = job.id, "jobs: finalize failed");
        }
    }

    async fn finalize(&self, job_id: i64, outcome: Outcome<'_>) -> Result<(), JobError> {
        let written = retry_with_delays(&FINALIZE_RETRY_DELAYS, || write_outcome(&self.pool, job_id, outcome)).await?;

        if !written {
            tracing::warn!(
                worker = %self.id,
                job_id,
                "jobs: job isn't running anymore; outcome discarded"
            );
        }

        Ok(())
    }
}

async fn connect_listener(pool: &PgPool, queue: &str) -> Result<PgListener, sqlx::Error> {
    let mut listener = PgListener::connect_with(pool).await?;
    listener.listen(&broadcast_channel(queue)).await?;
    Ok(listener)
}

async fn run_listener(queue: &'static str, pool: PgPool, wakeup: Arc<Notify>, stop: CancellationToken) {
    while !stop.is_cancelled() {
        let connected = tokio::select! {
            _ = stop.cancelled() => return,
            connected = connect_listener(&pool, queue) => connected,
        };

        let mut listener = match connected {
            Ok(listener) => listener,

            Err(e) => {
                tracing::error!(queue, error = %e, "jobs: listener connect failed");
                sleep_unless_stopped(LISTENER_RECONNECT_BACKOFF_TIME, &stop).await;
                continue;
            }
        };

        // Jobs enqueued before we started listening didn't notify anyone
        wakeup.notify_waiters();

        loop {
            let received = tokio::select! {
                _ = stop.cancelled() => return,
                received = listener.try_recv() => received,
            };

            match received {
                Ok(_) => wakeup.notify_waiters(),

                Err(e) => {
                    tracing::warn!(queue, error = %e, "jobs: listener recv failed; reconnecting");
                    sleep_unless_stopped(LISTENER_RECONNECT_BACKOFF_TIME, &stop).await;
                    break;
                }
            }
        }
    }
}

async fn sleep_unless_stopped(duration: std::time::Duration, stop: &CancellationToken) {
    tokio::select! {
        _ = stop.cancelled() => {}
        _ = tokio::time::sleep(duration) => {}
    }
}

fn broadcast_channel(queue: &str) -> String {
    format!("jobs_{queue}")
}

async fn pickup_a_job(pool: &PgPool, queue: &str) -> Result<Option<Model>, JobError> {
    let mut conn = pool.acquire().await?;
    get_next_job(queue, &mut conn).await
}
