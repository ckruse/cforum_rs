use cf_core::CoreError;
use cf_jobs::{EnqueueOpts, Job, WorkerError, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

use super::{ScaleError, records, write_versions};
use crate::AppState;

#[derive(Debug, Serialize, Deserialize)]
pub struct ResizeImageJob {
    pub medium_id: i64,
}

impl Job for ResizeImageJob {
    const NAME: &'static str = "ResizeImageJob";
    const QUEUE: &'static str = "default";
}

impl ResizeImageJob {
    pub async fn enqueue(medium_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
        let opts = EnqueueOpts {
            dedup_key: Some(format!("resize-image-{medium_id}")),
            ..EnqueueOpts::default()
        };

        cf_jobs::enqueue(Self { medium_id }, opts, db).await?;

        Ok(())
    }
}

impl WorkerJob<AppState> for ResizeImageJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        let filename = records::filename(self.medium_id, &state.pool)
            .await
            .map_err(|error| WorkerError::Retry(error.to_string()))?;

        let Some(filename) = filename else {
            return Ok(());
        };

        let media_dir = state.config.media_dir.clone();

        let written = tokio::task::spawn_blocking(move || write_versions(&media_dir, &filename))
            .await
            .map_err(|error| WorkerError::Retry(error.to_string()))?;

        match written {
            Ok(()) => Ok(()),
            Err(ScaleError::Undecodable(error)) => Err(WorkerError::Permanent(error)),
            Err(ScaleError::Io(error)) => Err(WorkerError::Retry(error.to_string())),
        }
    }
}
