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

use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};

use super::{NotifyError, Recipient, deliver, load_message, may_read, message_forum, user_options};
use crate::notifications::{self, ObjectType};
use crate::settings::Notify;
use crate::{AppState, paths};

#[derive(Serialize, Deserialize)]
pub struct NotifyThreadMovedJob {
    pub message_id: i64,
    pub from_forum_id: i64,
    pub actor_id: i64,
}

impl Job for NotifyThreadMovedJob {
    const NAME: &'static str = "NotifyThreadMovedJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<AppState> for NotifyThreadMovedJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        notify(&state, self).await?;
        Ok(())
    }
}

async fn notify(state: &AppState, job: &NotifyThreadMovedJob) -> Result<(), NotifyError> {
    let Some((thread, message)) = load_message(state, job.message_id).await? else {
        return Ok(());
    };

    let forum = message_forum(state, &message)?;
    let previous = state.forums().iter().find(|f| f.forum_id == job.from_forum_id).cloned();

    let subject = match previous {
        Some(previous) => {
            format!("Thread „{}“ wurde von „{}“ nach „{}“ verschoben", message.subject, previous.name, forum.name)
        }
        None => format!("Thread „{}“ wurde nach „{}“ verschoben", message.subject, forum.name),
    };

    let mut conn = state.pool.acquire().await?;
    let mut recipients = Vec::new();

    for user_id in notifications::thread_participants(thread.thread_id, &mut *conn).await? {
        if user_id == job.actor_id || !may_read(user_id, &forum, &mut conn).await? {
            continue;
        }

        let setting = user_options(state, user_id, forum.forum_id, &mut conn)
            .await?
            .notify_on_move
            .unwrap_or(Notify::No);

        if setting != Notify::No {
            recipients.push(Recipient {
                user_id,
                subject: subject.clone(),
                otype: ObjectType::ThreadMoved,
                email: setting == Notify::Email,
            });
        }
    }

    let path = paths::message_link(&state.config, Some(&forum), &thread, &message);
    deliver(state, &message, &path, recipients, &mut conn).await
}
