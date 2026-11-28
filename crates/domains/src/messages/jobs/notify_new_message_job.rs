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

use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};

use super::{NotifyError, Recipient, deliver, load_message, may_read, mention_recipients, message_forum, user_options};
use crate::messages::create::ancestor_ids;
use crate::notifications::{self, ObjectType};
use crate::settings::Notify;
use crate::{AppState, paths};

#[derive(Serialize, Deserialize)]
pub struct NotifyNewMessageJob {
    pub message_id: i64,
}

impl Job for NotifyNewMessageJob {
    const NAME: &'static str = "NotifyNewMessageJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<AppState> for NotifyNewMessageJob {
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

    let parent_author = message
        .parent_id
        .and_then(|id| thread.messages.iter().find(|m| m.message_id == id))
        .and_then(|parent| parent.user_id);

    for user_id in notifications::subscribers(&ancestor_ids(&thread, &message), &mut *conn).await? {
        if Some(user_id) == message.user_id
            || notified.contains(&user_id)
            || !may_read(user_id, &forum, &mut conn).await?
        {
            continue;
        }

        let setting = user_options(state, user_id, forum.forum_id, &mut conn)
            .await?
            .notify_on_abonement_activity
            .unwrap_or(Notify::No);

        let (subject, otype) = if parent_author == Some(user_id) {
            (
                format!("{} hat auf Ihren Beitrag „{}“ geantwortet", message.author, message.subject),
                ObjectType::MessageAnswer,
            )
        } else {
            (format!("neue Antwort von {}: „{}“", message.author, message.subject), ObjectType::MessageCreate)
        };

        recipients.push(Recipient {
            user_id,
            subject,
            otype,
            email: setting == Notify::Email,
        });
    }

    let path = paths::message_link(&state.config, Some(&forum), &thread, &message);
    deliver(state, &message, &path, recipients, &mut conn).await
}
