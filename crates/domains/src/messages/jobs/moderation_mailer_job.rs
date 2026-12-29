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

use askama::Template;
use cf_core::CoreError;
use cf_jobs::{EnqueueOpts, Job, WorkerJob};
use serde::{Deserialize, Serialize};

use super::{may_read, user_options};
use crate::mail::{Mail, SendMailJob};
use crate::messages::{self, MessageWithThread};
use crate::moderation_queue::report_reason;
use crate::settings::Notify;
use crate::{AppState, accounts, moderation_queue, paths};

#[derive(Serialize, Deserialize)]
pub struct ModerationMailerJob {
    pub entry_id: i64,
}

impl Job for ModerationMailerJob {
    const NAME: &'static str = "ModerationMailerJob";
    const QUEUE: &'static str = "mailers";
}

#[derive(thiserror::Error, Debug)]
enum JobError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),

    #[error("forum #{0} not found")]
    ForumNotFound(i64),

    #[error("Template error: {0}")]
    TemplateError(#[from] askama::Error),

    #[error("job error: {0}")]
    Job(#[from] cf_jobs::JobError),
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        match value {
            JobError::ForumNotFound(_) | JobError::TemplateError(_) => Self::Permanent(value.to_string()),
            _ => Self::Retry(value.to_string()),
        }
    }
}

#[derive(Template)]
#[template(path = "notifications/moderation_mail.html.j2")]
struct Html<'a> {
    username: &'a str,
    subject: &'a str,
    url: &'a str,
    reason: &'a str,
}

#[derive(Template)]
#[template(path = "notifications/moderation_mail.txt.j2")]
struct Txt<'a> {
    username: &'a str,
    subject: &'a str,
    url: &'a str,
    reason: &'a str,
}

impl WorkerJob<AppState> for ModerationMailerJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let mut conn = state.pool.acquire().await.map_err(JobError::from)?;

        let Some(entry) = moderation_queue::get_entry(self.entry_id, &mut conn)
            .await
            .map_err(JobError::from)?
        else {
            return Ok(());
        };

        let mut messages = messages::load_with_threads(vec![entry.message_id], None, &mut conn)
            .await
            .map_err(JobError::from)?;

        let Some(MessageWithThread { thread, message }) = messages.remove(&entry.message_id) else {
            return Ok(());
        };

        let forum = state
            .forums()
            .iter()
            .find(|forum| forum.forum_id == message.forum_id)
            .cloned()
            .ok_or(JobError::ForumNotFound(message.forum_id))?;

        let url = paths::message_url(&state.config, Some(&forum), &thread, message.message_id);
        let reason = report_reason(&entry);
        let mut mails = Vec::new();

        for user_id in moderation_queue::moderator_candidates(&forum, &mut conn)
            .await
            .map_err(JobError::from)?
        {
            if !may_read(user_id, &forum, &mut conn).await.map_err(JobError::from)? {
                continue;
            }

            let options = user_options(&state, user_id, forum.forum_id, &mut conn)
                .await
                .map_err(JobError::from)?;

            if options.notify_on_flagged != Some(Notify::Email) {
                continue;
            }

            let Some(user) = accounts::get_active_user(user_id, &mut *conn)
                .await
                .map_err(JobError::from)?
            else {
                continue;
            };

            let Some(to_email) = user.email else {
                continue;
            };

            let html = Html {
                username: &user.username,
                subject: &message.subject,
                url: &url,
                reason: &reason,
            }
            .render()
            .map_err(JobError::from)?;

            let text = Txt {
                username: &user.username,
                subject: &message.subject,
                url: &url,
                reason: &reason,
            }
            .render()
            .map_err(JobError::from)?;

            mails.push(Mail {
                to_email,
                to_name: user.username,
                bcc_sender: false,
                subject: format!("Beitrag gemeldet: „{}“", message.subject),
                html,
                text,
            });
        }

        let mut tx = state.pool.begin().await.map_err(JobError::from)?;

        for mail in mails {
            cf_jobs::enqueue(SendMailJob { mail }, EnqueueOpts::default(), &mut tx)
                .await
                .map_err(JobError::from)?;
        }

        tx.commit().await.map_err(JobError::from)?;

        Ok(())
    }
}
