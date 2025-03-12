use std::collections::HashSet;

use cf_core::CoreError;
use cf_domains::abilities::{self, Access};
use cf_domains::forums::Forum;
use cf_domains::messages::Message;
use cf_domains::notifications::{self, ObjectType};
use cf_domains::settings::{self, Notify};
use cf_domains::{AppState, accounts, paths};
use cf_jobs::{EnqueueOpts, Job, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};

use super::{NotificationMailerJob, load_message};

#[derive(Serialize, Deserialize)]
pub struct NotifyNewThreadJob {
    pub message_id: i64,
}

impl Job for NotifyNewThreadJob {
    const NAME: &'static str = "NotifyNewThreadJob";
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

    #[error("forum #{0} not found")]
    ForumNotFound(i64),
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        match value {
            JobError::ForumNotFound(_) => Self::Permanent(value.to_string()),
            _ => Self::Retry(value.to_string()),
        }
    }
}

struct Recipient {
    user_id: i64,
    subject: String,
    otype: ObjectType,
    email: bool,
}

impl WorkerJob<AppState> for NotifyNewThreadJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        notify(&state, self.message_id).await?;
        Ok(())
    }
}

async fn notify(state: &AppState, message_id: i64) -> Result<(), JobError> {
    let Some((thread, message)) = load_message(state, message_id).await? else {
        return Ok(());
    };

    let mut conn = state.pool.acquire().await?;

    let forum = state
        .forums()
        .iter()
        .find(|forum| forum.forum_id == message.forum_id)
        .cloned()
        .ok_or(JobError::ForumNotFound(message.forum_id))?;

    let mut notified = HashSet::new();
    let mut recipients = Vec::new();

    for user_id in mentioned_users(&message) {
        if !may_read(user_id, &forum, &mut conn).await? {
            continue;
        }

        notified.insert(user_id);

        let setting = mention_setting(state, user_id, forum.forum_id, &mut conn).await?;

        if setting != Notify::No {
            recipients.push(Recipient {
                user_id,
                subject: format!("{} hat Sie in einem neuen Beitrag „{}“ erwähnt", message.author, message.subject),
                otype: ObjectType::MessageMention,
                email: setting == Notify::Email,
            });
        }
    }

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
    let mut tx = conn.begin().await?;

    for recipient in recipients {
        notifications::create(
            recipient.user_id,
            &recipient.subject,
            &path,
            message.message_id,
            recipient.otype,
            &mut *tx,
        )
        .await?;

        if recipient.email {
            let job = NotificationMailerJob {
                user_id: recipient.user_id,
                message_id: message.message_id,
                subject: recipient.subject,
            };

            cf_jobs::enqueue(job, EnqueueOpts::default(), &mut tx).await?;
        }
    }

    tx.commit().await?;

    Ok(())
}

fn mentioned_users(message: &Message) -> Vec<i64> {
    let mut seen = HashSet::new();

    message
        .flags
        .mentions
        .iter()
        .filter(|(_, _, in_quote)| !in_quote)
        .map(|(_, user_id, _)| *user_id)
        .filter(|user_id| Some(*user_id) != message.user_id && seen.insert(*user_id))
        .collect()
}

async fn may_read(user_id: i64, forum: &Forum, conn: &mut PgConnection) -> Result<bool, JobError> {
    let Some(user) = accounts::get_active_user(user_id, &mut *conn).await? else {
        return Ok(false);
    };

    Ok(abilities::access_forum(Some(&user), forum, Access::Read, conn).await)
}

async fn mention_setting(
    state: &AppState,
    user_id: i64,
    forum_id: i64,
    conn: &mut PgConnection,
) -> Result<Notify, JobError> {
    let own = settings::load_user_settings(user_id, &mut *conn)
        .await?
        .and_then(|settings| settings.options.0.notify_on_mention);

    let setting = own.or(state.settings(Some(forum_id)).notify_on_mention);

    Ok(setting.unwrap_or(Notify::No))
}
