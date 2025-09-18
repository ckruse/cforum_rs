use cf_jobs::{CronJob, Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::AppState;

#[derive(Serialize, Deserialize, Default)]
pub struct PageCacheSweeperJob;

impl Job for PageCacheSweeperJob {
    const NAME: &'static str = "PageCacheSweeperJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for PageCacheSweeperJob {
    const SCHEDULE: &'static str = "0 * * * *";
}

impl WorkerJob<AppState> for PageCacheSweeperJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        state.page_cache.sweep().await;

        Ok(())
    }
}
