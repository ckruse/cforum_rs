use std::collections::HashSet;

use cf_domains::notifications::{self, ObjectType};
use cf_domains::settings::Notify;
use cf_domains::{AppState, paths};
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};

use super::{NotifyError, Recipient, deliver, load_message, may_read, mention_recipients, message_forum};

#[derive(Serialize, Deserialize)]
pub struct NotifyNewThreadJob {
    pub message_id: i64,
}

impl Job for NotifyNewThreadJob {
    const NAME: &'static str = "NotifyNewThreadJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<AppState> for NotifyNewThreadJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        notify(&state, self.message_id).await?;
        Ok(())
    }
}

async fn notify(state: &AppState, message_id: i64) -> Result<(), NotifyError> {
    let Some((thread, message)) = load_message(state, message_id).await? else {
        return Ok(());
    };

    let forum = message_forum(state, &message)?;
    let mut conn = state.pool.acquire().await?;

    let mut notified = HashSet::new();
    let subject = format!("{} hat Sie in einem neuen Beitrag „{}“ erwähnt", message.author, message.subject);
    let mut recipients = mention_recipients(state, &message, &forum, &subject, &[], &mut notified, &mut conn).await?;

    for (user_id, setting) in notifications::new_thread_watchers(&mut *conn).await? {
        if Some(user_id) == message.user_id
            || notified.contains(&user_id)
            || !may_read(user_id, &forum, &mut conn).await?
        {
            continue;
        }

        recipients.push(Recipient {
            user_id,
            subject: format!("neuer Thread von {}: „{}“", message.author, message.subject),
            otype: ObjectType::MessageAnswer,
            email: setting == Notify::Email,
        });
    }

    let path = paths::message_url(&state.config, Some(&forum), &thread, message.message_id);
    deliver(state, &message, &path, recipients, &mut conn).await
}
