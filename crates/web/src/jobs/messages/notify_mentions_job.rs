use std::collections::HashSet;

use cf_domains::{AppState, paths};
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};

use super::{NotifyError, deliver, load_message, mention_recipients, message_forum};

#[derive(Serialize, Deserialize)]
pub struct NotifyMentionsJob {
    pub message_id: i64,
    pub previous: Vec<i64>,
}

impl Job for NotifyMentionsJob {
    const NAME: &'static str = "NotifyMentionsJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<AppState> for NotifyMentionsJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        notify(&state, self.message_id, &self.previous).await?;
        Ok(())
    }
}

async fn notify(state: &AppState, message_id: i64, previous: &[i64]) -> Result<(), NotifyError> {
    let Some((thread, message)) = load_message(state, message_id).await? else {
        return Ok(());
    };

    let forum = message_forum(state, &message)?;
    let mut conn = state.pool.acquire().await?;

    let subject = format!("{} hat Sie im Beitrag „{}“ erwähnt", message.author, message.subject);
    let mut notified = HashSet::new();
    let recipients = mention_recipients(state, &message, &forum, &subject, previous, &mut notified, &mut conn).await?;

    let path = paths::message_url(&state.config, Some(&forum), &thread, message.message_id);
    deliver(state, &message, &path, recipients, &mut conn).await
}
