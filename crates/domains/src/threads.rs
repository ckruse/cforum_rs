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

use std::collections::HashMap;

use cf_core::CoreError;
use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgExecutor};

use crate::auditing::{self, Auditable};
use crate::messages::Message;
use crate::settings::{OpenClose, SortOrder};
use crate::visibility::Visibility;
use crate::{accounts, messages, tags};

pub mod archive;
mod archiver_job;
pub mod create;
pub mod moderation;
pub mod on_this_day;
pub mod query;
pub mod slug;
pub mod tree;

pub use archiver_job::ArchiverJob;
pub use query::ThreadQuery;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub struct Flags {
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub no_archive: bool,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Thread {
    pub thread_id: i64,
    pub forum_id: i64,
    pub tid: Option<i64>,
    pub message_id: i64,

    pub slug: String,
    pub archived: bool,
    pub deleted: bool,
    pub sticky: bool,
    pub flags: sqlx::types::Json<Flags>,

    pub created_at: DateTime,
    pub updated_at: DateTime,
    pub latest_message: DateTime,

    #[serde(skip)]
    #[sqlx(default)]
    pub open_state: Option<OpenClose>,

    #[serde(skip)]
    #[sqlx(default)]
    pub is_invisible: bool,

    #[serde(skip)]
    #[sqlx(skip)]
    pub messages: Vec<Message>,
}

impl Auditable for Thread {
    const RELATION: &'static str = "threads";

    fn audit_id(&self) -> i64 {
        self.thread_id
    }

    async fn serialize(&self, db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        let messages: Vec<Message> = sqlx::query_as("SELECT * FROM messages WHERE thread_id = $1 ORDER BY message_id")
            .bind(self.thread_id)
            .fetch_all(&mut *db)
            .await?;

        let mut json = auditing::to_json(self)?;
        json["messages"] = auditing::to_json(&messages)?;

        Ok(json)
    }
}

impl Thread {
    pub fn root(&self) -> Option<&Message> {
        self.messages.iter().find(|m| m.message_id == self.message_id)
    }

    pub fn answer_count(&self) -> usize {
        self.messages.iter().filter(|m| m.message_id != self.message_id).count()
    }

    pub fn first_unread(&self) -> Option<&Message> {
        self.messages.iter().find(|m| !m.is_read)
    }

    pub fn newest_message(&self) -> Option<&Message> {
        self.messages.last()
    }

    pub fn tree(&self, order: SortOrder) -> Option<tree::Node<'_>> {
        tree::build(&self.messages, self.message_id, order)
    }
}

#[tracing::instrument(name = "threads.load_messages", skip_all, fields(threads = threads.len()))]
pub async fn load_messages(threads: &mut [Thread], vis: &Visibility, db: &mut PgConnection) -> Result<(), CoreError> {
    let thread_ids = threads.iter().map(|t| t.thread_id).collect::<Vec<_>>();
    let messages = messages::list_for_threads(&thread_ids, vis, &mut *db).await?;

    assign_messages(threads, messages, db).await
}

pub async fn load_root_messages(
    threads: &mut [Thread],
    vis: &Visibility,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    let thread_ids = threads.iter().map(|t| t.thread_id).collect::<Vec<_>>();
    let messages = messages::list_roots_for_threads(&thread_ids, vis, &mut *db).await?;

    assign_messages(threads, messages, db).await
}

async fn assign_messages(
    threads: &mut [Thread],
    messages: Vec<Message>,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    let mut user_ids = messages.iter().filter_map(|m| m.user_id).collect::<Vec<_>>();
    user_ids.sort_unstable();
    user_ids.dedup();

    let authors = accounts::load_authors(&user_ids, &mut *db).await?;
    let mut by_thread: HashMap<i64, Vec<Message>> = HashMap::new();

    for mut message in messages {
        message.user = message.user_id.and_then(|id| authors.get(&id).cloned());
        by_thread.entry(message.thread_id).or_default().push(message);
    }

    for thread in threads.iter_mut() {
        thread.messages = by_thread.remove(&thread.thread_id).unwrap_or_default();
    }

    Ok(())
}

#[derive(Debug, Clone)]
pub struct ThreadPage {
    pub threads: Vec<Thread>,
    pub total: i64,
    pub pages: i64,
    pub per_page: i64,
}

pub const DEFAULT_THREADS_LIMIT: i64 = 50;

pub async fn load_tags(threads: &mut [Thread], db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    let message_ids = threads
        .iter()
        .flat_map(|t| t.messages.iter().map(|m| m.message_id))
        .collect::<Vec<_>>();

    let mut tags = tags::list_for_messages(&message_ids, db).await?;

    for message in threads.iter_mut().flat_map(|t| t.messages.iter_mut()) {
        message.tags = tags.remove(&message.message_id).unwrap_or_default();
    }

    Ok(())
}

pub async fn open_thread(
    thread_id: i64,
    user_id: i64,
    auto: OpenClose,
    db: impl PgExecutor<'_>,
) -> Result<(), CoreError> {
    match auto {
        OpenClose::Open => {
            sqlx::query!("DELETE FROM opened_closed_threads WHERE thread_id = $1 AND user_id = $2", thread_id, user_id)
                .execute(db)
                .await?;
        }

        OpenClose::Closed => {
            sqlx::query!(
                r#"
                INSERT INTO opened_closed_threads (thread_id, user_id, state)
                VALUES ($1, $2, 'open')
                ON CONFLICT (thread_id, user_id) DO UPDATE SET state = 'open'
                "#,
                thread_id,
                user_id
            )
            .execute(db)
            .await?;
        }
    }

    Ok(())
}

pub async fn close_thread(
    thread_id: i64,
    user_id: i64,
    auto: OpenClose,
    db: impl PgExecutor<'_>,
) -> Result<(), CoreError> {
    match auto {
        OpenClose::Open => {
            sqlx::query!(
                r#"
                INSERT INTO opened_closed_threads (thread_id, user_id, state)
                VALUES ($1, $2, 'closed')
                ON CONFLICT (thread_id, user_id) DO UPDATE SET state = 'closed'
                "#,
                thread_id,
                user_id
            )
            .execute(db)
            .await?;
        }

        OpenClose::Closed => {
            sqlx::query!("DELETE FROM opened_closed_threads WHERE thread_id = $1 AND user_id = $2", thread_id, user_id)
                .execute(db)
                .await?;
        }
    }

    Ok(())
}

pub async fn hide_thread(thread_id: i64, user_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!(
        r#"
        INSERT INTO invisible_threads (user_id, thread_id)
        VALUES ($1, $2)
        ON CONFLICT (user_id, thread_id) DO NOTHING
        "#,
        user_id,
        thread_id
    )
    .execute(db)
    .await?;

    Ok(())
}

pub async fn unhide_thread(thread_id: i64, user_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM invisible_threads WHERE user_id = $1 AND thread_id = $2", user_id, thread_id)
        .execute(db)
        .await?;

    Ok(())
}

pub(crate) async fn lock_open_thread(thread_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
    let archived = sqlx::query_scalar!("SELECT archived FROM threads WHERE thread_id = $1 FOR SHARE", thread_id)
        .fetch_optional(db)
        .await?;

    match archived {
        Some(false) => Ok(()),
        _ => Err(CoreError::Forbidden),
    }
}

pub(crate) async fn lock_open_thread_exclusive(thread_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
    let archived = sqlx::query_scalar!("SELECT archived FROM threads WHERE thread_id = $1 FOR UPDATE", thread_id)
        .fetch_optional(db)
        .await?;

    match archived {
        Some(false) => Ok(()),
        _ => Err(CoreError::Forbidden),
    }
}

pub(crate) async fn lock_thread_exclusive(thread_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
    sqlx::query_scalar!("SELECT thread_id FROM threads WHERE thread_id = $1 FOR UPDATE", thread_id)
        .fetch_optional(db)
        .await?;

    Ok(())
}
