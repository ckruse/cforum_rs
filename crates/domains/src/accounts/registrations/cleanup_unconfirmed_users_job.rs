use cf_jobs::{CronJob, Job, WorkerError, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::accounts::delete_user;
use crate::auditing::Act;
use crate::effects::Effects;

#[derive(Serialize, Deserialize, Default)]
pub struct CleanupUnconfirmedUsersJob;

impl Job for CleanupUnconfirmedUsersJob {
    const NAME: &'static str = "CleanupUnconfirmedUsersJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for CleanupUnconfirmedUsersJob {
    const SCHEDULE: &'static str = "0 1 * * *";
}

impl WorkerJob<AppState> for CleanupUnconfirmedUsersJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let mut tx = state.pool.begin().await?;

        let users = sqlx::query_scalar!(
            r#"
            UPDATE users
            SET active = false, in_deletion = true
            WHERE
                confirmed_at IS NULL
                AND GREATEST(created_at, confirmation_sent_at) + INTERVAL '48 hours' <= NOW() AT TIME ZONE 'utc'
                AND NOT in_deletion
            RETURNING user_id
            "#
        )
        .fetch_all(&mut *tx)
        .await?;

        let mut effects = Effects::new();

        for user_id in users {
            let deleted = delete_user(user_id, Act::Autodestroy, None, &mut tx)
                .await
                .map_err(|e| WorkerError::Retry(e.to_string()))?;

            effects = effects.merge(deleted);
        }

        tx.commit().await?;
        effects.apply(&state).await;

        Ok(())
    }
}
