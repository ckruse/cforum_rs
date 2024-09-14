use pretty_assertions::assert_eq;
use serde::{Deserialize, Serialize};
use sqlx::postgres::PgPoolOptions;

use super::*;
use crate::{Job, Model, WorkerError};

#[derive(Serialize, Deserialize)]
struct MailJob;

impl Job for MailJob {
    const NAME: &'static str = "MailJob";
    const QUEUE: &'static str = "mailers";
}

impl WorkerJob<()> for MailJob {
    async fn execute(&self, _ctx: (), _job: &Model) -> Result<(), WorkerError> {
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct DefaultJob;

impl Job for DefaultJob {
    const NAME: &'static str = "DefaultJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<()> for DefaultJob {
    async fn execute(&self, _ctx: (), _job: &Model) -> Result<(), WorkerError> {
        Ok(())
    }
}

#[tokio::test]
async fn resolve_queues_merges_jobs_and_worker_config() {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://localhost/unused")
        .unwrap();

    let registry = Registry::new(pool, ())
        .register::<MailJob>()
        .register::<DefaultJob>()
        .queue("default", 4)
        .queue("idle", 2);

    assert_eq!(vec![("default", 4), ("idle", 2), ("mailers", 1)], registry.resolve_queues());
}
