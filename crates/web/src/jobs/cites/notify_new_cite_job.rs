use cf_core::CoreError;
use cf_domains::live::LiveEvent;
use cf_domains::notifications::{self, ObjectType};
use cf_domains::settings::Notify;
use cf_domains::{AppState, cites, paths};
use cf_jobs::{EnqueueOpts, Job, WorkerJob};
use serde::{Deserialize, Serialize};

use super::CiteNotificationMailerJob;

#[derive(Serialize, Deserialize)]
pub struct NotifyNewCiteJob {
    pub cite_id: i64,
}

impl Job for NotifyNewCiteJob {
    const NAME: &'static str = "NotifyNewCiteJob";
    const QUEUE: &'static str = "default";
}

#[derive(thiserror::Error, Debug)]
enum JobError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),

    #[error("job error: {0}")]
    Job(#[from] cf_jobs::JobError),
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        Self::Retry(value.to_string())
    }
}

impl WorkerJob<AppState> for NotifyNewCiteJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        notify(&state, self.cite_id).await?;
        Ok(())
    }
}

async fn notify(state: &AppState, cite_id: i64) -> Result<(), JobError> {
    let Some(cite) = cites::get_cite(cite_id, &state.pool).await? else {
        return Ok(());
    };

    let subject = format!(
        "{} hat ein neues Zitat vorgeschlagen (Zitat #{})",
        cite.creator.as_deref().unwrap_or_default(),
        cite.cite_id
    );
    let path = paths::cite_url(&state.config, cite.cite_id);

    let mut tx = state.pool.begin().await?;
    let mut created = Vec::new();

    for (user_id, setting) in notifications::cite_watchers(cite.creator_user_id, &mut *tx).await? {
        let notification_id =
            notifications::create(user_id, &subject, &path, cite.cite_id, ObjectType::CiteCreate, &mut *tx).await?;

        created.push(LiveEvent::NotificationCreated {
            user_id,
            subject: subject.clone(),
            path: paths::notification_url(&state.config, notification_id),
        });

        if setting == Notify::Email {
            let job = CiteNotificationMailerJob {
                user_id,
                cite_id: cite.cite_id,
                subject: subject.clone(),
            };

            cf_jobs::enqueue(job, EnqueueOpts::default(), &mut tx).await?;
        }
    }

    tx.commit().await?;

    for event in created {
        state.live.publish(event);
    }

    Ok(())
}
