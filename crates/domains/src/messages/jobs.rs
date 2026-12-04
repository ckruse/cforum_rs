/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

use std::collections::HashSet;
use std::sync::Arc;

use cf_core::CoreError;
use cf_jobs::EnqueueOpts;
use sqlx::{Connection, PgConnection};

use crate::effects::Effects;
use crate::forums::Forum;
use crate::groups::AccessLevel;
use crate::messages::Message;
use crate::notifications::{self, ObjectType};
use crate::settings::{self, Notify, Options};
use crate::threads::{Thread, ThreadQuery};
use crate::{AppState, abilities, accounts, paths};

mod index_message_images_job;
mod moderation_mailer_job;
mod notification_mailer_job;
mod notify_mentions_job;
mod notify_new_message_job;
mod notify_new_thread_job;
mod notify_thread_moved_job;

pub use index_message_images_job::IndexMessageImagesJob;
pub use moderation_mailer_job::ModerationMailerJob;
pub use notification_mailer_job::NotificationMailerJob;
pub use notify_mentions_job::NotifyMentionsJob;
pub use notify_new_message_job::NotifyNewMessageJob;
pub use notify_new_thread_job::NotifyNewThreadJob;
pub use notify_thread_moved_job::NotifyThreadMovedJob;

#[derive(thiserror::Error, Debug)]
enum NotifyError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),

    #[error("job error: {0}")]
    Job(#[from] cf_jobs::JobError),

    #[error("forum #{0} not found")]
    ForumNotFound(i64),
}

impl From<NotifyError> for cf_jobs::WorkerError {
    fn from(value: NotifyError) -> Self {
        match value {
            NotifyError::ForumNotFound(_) => Self::Permanent(value.to_string()),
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

async fn load_message(state: &AppState, message_id: i64) -> Result<Option<(Thread, Message)>, CoreError> {
    let forum_ids = state.forums().iter().map(|forum| forum.forum_id).collect();

    let thread = ThreadQuery::new()
        .forums(forum_ids)
        .message_id(message_id)
        .with_messages(true)
        .fetch_optional(&state.pool)
        .await?;

    let Some(mut thread) = thread else {
        return Ok(None);
    };

    let Some(index) = thread
        .messages
        .iter()
        .position(|message| message.message_id == message_id)
    else {
        return Ok(None);
    };

    let message = thread.messages.swap_remove(index);

    Ok(Some((thread, message)))
}

fn message_forum(state: &AppState, message: &Message) -> Result<Arc<Forum>, NotifyError> {
    state
        .forums()
        .iter()
        .find(|forum| forum.forum_id == message.forum_id)
        .cloned()
        .ok_or(NotifyError::ForumNotFound(message.forum_id))
}

async fn mention_recipients(
    state: &AppState,
    message: &Message,
    forum: &Forum,
    subject: &str,
    previous: &[i64],
    notified: &mut HashSet<i64>,
    conn: &mut PgConnection,
) -> Result<Vec<Recipient>, NotifyError> {
    let mut recipients = Vec::new();

    for user_id in mentioned_users(message) {
        if previous.contains(&user_id) || !may_read(user_id, forum, conn).await? {
            continue;
        }

        notified.insert(user_id);

        let setting = user_options(state, user_id, forum.forum_id, conn)
            .await?
            .notify_on_mention
            .unwrap_or(Notify::No);

        if setting != Notify::No {
            recipients.push(Recipient {
                user_id,
                subject: subject.to_owned(),
                otype: ObjectType::MessageMention,
                email: setting == Notify::Email,
            });
        }
    }

    Ok(recipients)
}

async fn deliver(
    state: &AppState,
    message: &Message,
    path: &str,
    recipients: Vec<Recipient>,
    conn: &mut PgConnection,
) -> Result<(), NotifyError> {
    let mut tx = conn.begin().await?;
    let mut effects = Effects::new();

    for recipient in recipients {
        let notification_id = notifications::create(
            recipient.user_id,
            &recipient.subject,
            path,
            message.message_id,
            recipient.otype,
            &state.config,
            &mut tx,
        )
        .await?;

        effects = effects.notification(
            recipient.user_id,
            recipient.subject.clone(),
            paths::notification_url(&state.config, notification_id),
        );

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
    effects.apply(state).await;

    Ok(())
}

pub fn mentioned_users(message: &Message) -> Vec<i64> {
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

async fn may_read(user_id: i64, forum: &Forum, conn: &mut PgConnection) -> Result<bool, CoreError> {
    let Some(user) = accounts::get_active_user(user_id, &mut *conn).await? else {
        return Ok(false);
    };

    abilities::access_forum(Some(&user), forum, AccessLevel::Read, conn).await
}

async fn user_options(
    state: &AppState,
    user_id: i64,
    forum_id: i64,
    conn: &mut PgConnection,
) -> Result<Options, CoreError> {
    let forum_settings = state.settings(Some(forum_id));

    let options = match settings::load_user_settings(user_id, &mut *conn).await? {
        Some(own) => own.options.0.or(&forum_settings),
        None => (*forum_settings).clone(),
    };

    Ok(options)
}
