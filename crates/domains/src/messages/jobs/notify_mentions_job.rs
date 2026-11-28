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

use super::{NotifyError, deliver, load_message, mention_recipients, message_forum};
use crate::{AppState, paths};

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

    let path = paths::message_link(&state.config, Some(&forum), &thread, &message);
    deliver(state, &message, &path, recipients, &mut conn).await
}
