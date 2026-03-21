use cf_domains::{AppState, accounts};
use cf_jobs::{CronJob, EnqueueOpts, Job, WorkerError, WorkerJob};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::InactivityNotificationMailerJob;

#[derive(Serialize, Deserialize, Default)]
pub struct InactivityNotificationJob;

impl Job for InactivityNotificationJob {
    const NAME: &'static str = "InactivityNotificationJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for InactivityNotificationJob {
    const SCHEDULE: &'static str = "17 4 * * *";
}

impl WorkerJob<AppState> for InactivityNotificationJob {
    async fn execute(&self, state: AppState, job: &cf_jobs::Model) -> Result<(), WorkerError> {
        let today = job.run_at.to_jiff().to_zoned(TimeZone::UTC).date();
        let mut conn = state.pool.acquire().await?;

        for (years, max_messages) in accounts::INACTIVITY_LIMITS {
            let users = accounts::inactivity_candidates(years, max_messages, today, &mut *conn)
                .await
                .map_err(|e| WorkerError::Retry(e.to_string()))?;

            for user_id in users {
                let opts = EnqueueOpts {
                    run_at: None,
                    dedup_key: Some(format!("inactivity:{user_id}:{today}")),
                };

                cf_jobs::enqueue(InactivityNotificationMailerJob { user_id, years }, opts, &mut conn).await?;
            }
        }

        Ok(())
    }
}
