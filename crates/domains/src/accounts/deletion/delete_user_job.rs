use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::live::{Affected, LiveEvent};

#[derive(Serialize, Deserialize)]
pub struct DeleteUserJob {
    pub user_id: i64,
}

impl Job for DeleteUserJob {
    const NAME: &'static str = "DeleteUserJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<AppState> for DeleteUserJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let mut tx = state.pool.begin().await?;

        sqlx::query!("DELETE FROM users WHERE user_id = $1 AND in_deletion = true", self.user_id)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;

        state.users.invalidate(&self.user_id).await;
        state
            .live
            .publish(LiveEvent::AccessChanged(Affected::Users(vec![self.user_id])));

        Ok(())
    }
}
