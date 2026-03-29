use cf_jobs::{EnqueueOpts, Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::effects::Effects;
use crate::live::Affected;
use crate::search::IndexMessageJob;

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

        let message_ids = sqlx::query_scalar!("SELECT message_id FROM messages WHERE user_id = $1", self.user_id)
            .fetch_all(&mut *tx)
            .await?;

        let deleted = sqlx::query!("DELETE FROM users WHERE user_id = $1 AND in_deletion = true", self.user_id)
            .execute(&mut *tx)
            .await?;

        let mut effects = Effects::new().access_changed(Affected::Users(vec![self.user_id]));

        if deleted.rows_affected() > 0 {
            for message_id in message_ids {
                cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
            }

            effects = effects.all_pages();
        }

        tx.commit().await?;
        effects.apply(&state).await;

        Ok(())
    }
}
