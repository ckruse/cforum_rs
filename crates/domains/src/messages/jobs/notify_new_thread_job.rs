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

use super::{NotifyError, Recipient, deliver, load_message, may_read, mention_recipients, message_forum};
use crate::notifications::{self, ObjectType};
use crate::settings::Notify;
use crate::{AppState, paths};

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

    let path = paths::message_link(&state.config, Some(&forum), &thread, &message);
    deliver(state, &message, &path, recipients, &mut conn).await
}
