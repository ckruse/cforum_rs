use cf_core::CoreError;
use cf_jobs::{CronJob, Job, WorkerError, WorkerJob};
use serde::{Deserialize, Serialize};

use super::{delete, records};
use crate::AppState;

const BATCH_SIZE: i64 = 100;

#[derive(Serialize, Deserialize, Default)]
pub struct CleanImagesJob;

impl Job for CleanImagesJob {
    const NAME: &'static str = "CleanImagesJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for CleanImagesJob {
    const SCHEDULE: &'static str = "0 0 * * *";
}

impl WorkerJob<AppState> for CleanImagesJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        clean_images(&state)
            .await
            .map_err(|error| WorkerError::Retry(error.to_string()))
    }
}

async fn clean_images(state: &AppState) -> Result<(), CoreError> {
    let mut conn = state.pool.acquire().await?;
    let mut after_id = 0;

    loop {
        let orphans = records::orphans(after_id, BATCH_SIZE, &mut *conn).await?;

        let Some(last) = orphans.last() else {
            return Ok(());
        };

        after_id = last.medium_id;

        for medium in &orphans {
            if !records::referenced_in_content(&medium.filename, &mut *conn).await? {
                delete(&state.config.media_dir, medium, None, &mut conn).await?;
            }
        }
    }
}
