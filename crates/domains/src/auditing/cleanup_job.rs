use cf_jobs::{CronJob, Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::AppState;

#[derive(Serialize, Deserialize, Default)]
pub struct AuditingCleanupJob;

impl Job for AuditingCleanupJob {
    const NAME: &'static str = "AuditingCleanupJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for AuditingCleanupJob {
    const SCHEDULE: &'static str = "0 2 * * *";
}

impl WorkerJob<AppState> for AuditingCleanupJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        sqlx::query!("DELETE FROM auditing WHERE created_at < NOW() AT TIME ZONE 'utc' - interval '12 months'")
            .execute(&state.pool)
            .await?;

        Ok(())
    }
}
