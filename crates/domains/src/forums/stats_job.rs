use cf_jobs::{CronJob, Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::AppState;

#[derive(Serialize, Deserialize, Default)]
pub struct ForumStatsJob;

impl Job for ForumStatsJob {
    const NAME: &'static str = "ForumStatsJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for ForumStatsJob {
    const SCHEDULE: &'static str = "0 0 * * *";
}

impl WorkerJob<AppState> for ForumStatsJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        tracing::info!("regenerating forum statistics");

        sqlx::query!("SELECT gen_forum_stats(forum_id::integer) FROM forums")
            .fetch_all(&state.pool)
            .await?;

        Ok(())
    }
}
