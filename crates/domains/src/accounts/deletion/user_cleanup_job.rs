use cf_jobs::{CronJob, Job, WorkerError, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::accounts::delete_user;
use crate::auditing::Act;
use crate::effects::Effects;

#[derive(Serialize, Deserialize, Default)]
pub struct UserCleanupJob;

impl Job for UserCleanupJob {
    const NAME: &'static str = "UserCleanupJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for UserCleanupJob {
    const SCHEDULE: &'static str = "0 1 * * *";
}

impl WorkerJob<AppState> for UserCleanupJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        let mut tx = state.pool.begin().await?;

        let users = sqlx::query_scalar!(
            r#"
            SELECT user_id
            FROM users
            WHERE
                NOT in_deletion
                AND (
                    (
                        COALESCE(last_visit, created_at) + INTERVAL '30 days' <= NOW() AT TIME ZONE 'utc'
                        AND NOT EXISTS (
                            SELECT 1 FROM messages WHERE messages.user_id = users.user_id AND NOT messages.deleted
                        )
                    )
                    OR inactivity_notification_sent_at + INTERVAL '30 days' < NOW() AT TIME ZONE 'utc'
                )
            ORDER BY user_id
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
