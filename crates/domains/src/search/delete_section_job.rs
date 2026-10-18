use cf_jobs::{Job, WorkerError, WorkerJob};
use jiff::SignedDuration;
use serde::{Deserialize, Serialize};

use super::DOCUMENTS_PER_STEP;
use crate::AppState;

#[derive(Serialize, Deserialize)]
pub struct DeleteSearchSectionJob {
    pub search_section_id: i32,
}

impl Job for DeleteSearchSectionJob {
    const NAME: &'static str = "DeleteSearchSectionJob";
    const QUEUE: &'static str = "default";
    const TIMEOUT: Option<SignedDuration> = None;
}

impl WorkerJob<AppState> for DeleteSearchSectionJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        let in_deletion = sqlx::query_scalar!(
            r#"
            SELECT EXISTS(SELECT 1 FROM search_sections WHERE search_section_id = $1 AND in_deletion) AS "exists!"
            "#,
            self.search_section_id
        )
        .fetch_one(&state.pool)
        .await?;

        if !in_deletion {
            return Ok(());
        }

        loop {
            let deleted = super::delete_section_documents_step(self.search_section_id, DOCUMENTS_PER_STEP, &state.pool)
                .await
                .map_err(|error| WorkerError::Retry(error.to_string()))?;

            if deleted == 0 {
                break;
            }
        }

        sqlx::query!(
            "DELETE FROM search_sections WHERE search_section_id = $1 AND in_deletion",
            self.search_section_id
        )
        .execute(&state.pool)
        .await?;

        Ok(())
    }
}
