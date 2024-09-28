use cf_jobs::{CronJob, Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::AppState;

#[derive(Serialize, Deserialize, Default)]
pub struct CleanTokensJob;

impl Job for CleanTokensJob {
    const NAME: &'static str = "CleanTokensJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for CleanTokensJob {
    const SCHEDULE: &'static str = "0 * * * *";
}

impl WorkerJob<AppState> for CleanTokensJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        sqlx::query!(
            r#"
            DELETE FROM remember_tokens
            WHERE
                expires_at < NOW()
                OR replaced_at < NOW() - interval '60 seconds'
            "#
        )
        .execute(&state.pool)
        .await?;

        Ok(())
    }
}
