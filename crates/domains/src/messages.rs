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
use std::sync::Arc;

use cf_core::CoreError;
use cf_query_builder::{self as sql, SelectStatement};
use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgExecutor};

use crate::accounts::{self, Author};
use crate::auditing::{self, Auditable};
use crate::forums::Forum;
use crate::tags::{self, Tag};
use crate::threads::Thread;
use crate::visibility::Visibility;

pub mod composition;
pub mod create;
pub mod deletion;
pub mod jobs;
mod marked;
pub mod no_answer;
pub mod rendering;
pub mod update;
pub mod versions;
pub mod votes;

pub use marked::{MarkedList, marked_messages};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, sqlx::Type)]
#[serde(rename_all = "kebab-case")]
#[sqlx(type_name = "varchar", rename_all = "kebab-case")]
pub enum MessageFormat {
    Cforum,
    Html,
    Markdown,
    MarkdownBlog,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub struct Flags {
    #[serde(default)]
    pub mentions: Vec<(String, i64, bool)>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "cf_core::serde_tools::option_yes_no"
    )]
    pub no_answer_admin: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub no_answer: bool,
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub accepted: bool,
    pub reason: Option<String>,
}

impl Flags {
    pub fn no_answer(&self) -> bool {
        self.no_answer_admin.unwrap_or(self.no_answer)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MessageRef<'a> {
    pub forum: &'a Forum,
    pub thread: &'a Thread,
    pub message: &'a Message,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Message {
    pub message_id: i64,
    pub thread_id: i64,
    pub forum_id: i64,
    pub parent_id: Option<i64>,
    pub user_id: Option<i64>,
    pub mid: Option<i64>,

    pub upvotes: i32,
    pub downvotes: i32,

    pub draft: bool,
    pub deleted: bool,
    pub format: MessageFormat,
    pub flags: sqlx::types::Json<Flags>,

    pub created_at: DateTime,
    pub updated_at: DateTime,

    pub author: String,
    pub uuid: Option<String>,
    pub ip: Option<String>,
    pub email: Option<String>,
    pub homepage: Option<String>,

    pub problematic_site: Option<String>,
    pub subject: String,
    pub content: String,

    pub editor_id: Option<i64>,
    pub edit_author: Option<String>,

    pub thumbnail: Option<String>,
    pub thumbnail_alt: Option<String>,
    pub excerpt: Option<String>,

    #[serde(skip)]
    #[sqlx(default)]
    pub is_read: bool,
    #[serde(skip)]
    #[sqlx(default)]
    pub is_subscribed: bool,
    #[serde(skip)]
    #[sqlx(default)]
    pub is_interesting: bool,
    #[serde(skip)]
    #[sqlx(default)]
    pub own_vote: Option<votes::VoteType>,

    #[serde(skip)]
    #[sqlx(skip)]
    pub user: Option<Arc<Author>>,
    #[serde(skip)]
    #[sqlx(skip)]
    pub tags: Vec<Tag>,
}

impl Auditable for Message {
    const RELATION: &'static str = "messages";

    fn audit_id(&self) -> i64 {
        self.message_id
    }

    async fn serialize(&self, db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        let tags = tags::list_for_messages(&[self.message_id], &mut *db)
            .await?
            .remove(&self.message_id)
            .unwrap_or_default();

        let thread: Thread = sqlx::query_as("SELECT * FROM threads WHERE thread_id = $1")
            .bind(self.thread_id)
            .fetch_one(&mut *db)
            .await?;

        let mut json = auditing::to_json(self)?;
        json["tags"] = auditing::to_json(&tags)?;
        json["thread"] = auditing::to_json(&thread)?;

        Ok(json)
    }
}

impl Message {
    pub fn is_open(&self) -> bool {
        !self.deleted && !self.flags.no_answer()
    }
}

#[derive(Debug, Clone)]
pub struct MessageWithThread {
    pub thread: Thread,
    pub message: Message,
}

#[derive(Debug, Clone)]
pub struct MessagePage {
    pub messages: Vec<MessageWithThread>,
    pub total: i64,
    pub pages: i64,
}

pub(crate) async fn attach_tags<'a>(
    messages: impl IntoIterator<Item = &'a mut Message>,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    let messages = messages.into_iter().collect::<Vec<_>>();
    let message_ids = messages.iter().map(|message| message.message_id).collect::<Vec<_>>();
    let message_tags = tags::list_for_messages(&message_ids, &mut *db).await?;

    for message in messages {
        message.tags = message_tags.get(&message.message_id).cloned().unwrap_or_default();
    }

    Ok(())
}

pub(crate) async fn with_threads(
    mut messages: Vec<Message>,
    db: &mut PgConnection,
) -> Result<Vec<MessageWithThread>, CoreError> {
    let mut user_ids = messages.iter().filter_map(|m| m.user_id).collect::<Vec<_>>();
    user_ids.sort_unstable();
    user_ids.dedup();

    let authors = accounts::load_authors(&user_ids, &mut *db).await?;

    for message in &mut messages {
        message.user = message.user_id.and_then(|id| authors.get(&id).cloned());
    }

    let thread_ids = messages.iter().map(|m| m.thread_id).collect::<Vec<_>>();
    let threads: HashMap<i64, Thread> = sql::select()
        .select("*")
        .from("threads")
        .and_where_with_args("thread_id = ANY($n)", vec![thread_ids])?
        .into_query_as::<Thread>()
        .fetch_all(&mut *db)
        .await?
        .into_iter()
        .map(|thread| (thread.thread_id, thread))
        .collect();

    Ok(messages
        .into_iter()
        .filter_map(|message| {
            let thread = threads.get(&message.thread_id)?.clone();
            Some(MessageWithThread { thread, message })
        })
        .collect())
}

pub(crate) async fn load_with_threads(
    message_ids: Vec<i64>,
    viewer: Option<i64>,
    db: &mut PgConnection,
) -> Result<HashMap<i64, MessageWithThread>, CoreError> {
    let messages: Vec<Message> = with_user_flags(
        sql::select()
            .select("m.*")
            .from("messages m")
            .and_where_with_args("m.message_id = ANY($n)", vec![message_ids])?,
        viewer,
    )?
    .into_query_as()
    .fetch_all(&mut *db)
    .await?;

    Ok(with_threads(messages, db)
        .await?
        .into_iter()
        .map(|entry| (entry.message.message_id, entry))
        .collect())
}

#[tracing::instrument(name = "messages.list_for_threads", skip_all)]
pub async fn list_for_threads(
    thread_ids: &[i64],
    vis: &Visibility,
    db: impl PgExecutor<'_>,
) -> Result<Vec<Message>, CoreError> {
    let query = sql::select()
        .select("m.*")
        .from("messages m")
        .and_where_with_args("m.thread_id = ANY($n)", vec![thread_ids.to_vec()])?;

    let query = with_user_flags(query, vis.user_id)?;

    vis.restrict_messages(query, "m")?
        .order_by("m.thread_id")
        .order_by("m.created_at")
        .order_by("m.message_id")
        .into_query_as()
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

pub async fn list_roots_for_threads(
    thread_ids: &[i64],
    vis: &Visibility,
    db: impl PgExecutor<'_>,
) -> Result<Vec<Message>, CoreError> {
    let query = sql::select()
        .select("m.*")
        .from("messages m")
        .inner_join("threads t", "t.message_id = m.message_id")
        .and_where_with_args("t.thread_id = ANY($n)", vec![thread_ids.to_vec()])?;

    let query = with_user_flags(query, vis.user_id)?;

    vis.restrict_messages(query, "m")?
        .order_by("m.thread_id")
        .into_query_as()
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

pub(crate) fn with_user_flags(query: SelectStatement, user_id: Option<i64>) -> Result<SelectStatement, CoreError> {
    let Some(user_id) = user_id else {
        return Ok(query);
    };

    let query = query
        .select_with_args(
            "(EXISTS (SELECT 1 FROM read_messages r WHERE r.message_id = m.message_id AND r.user_id = $n) OR \
             (m.deleted AND NULLIF(m.flags->>'reason', '') IS NOT NULL)) AS is_read",
            vec![user_id],
        )?
        .select_with_args(
            "EXISTS (SELECT 1 FROM subscriptions s WHERE s.message_id = m.message_id AND s.user_id = $n) AS \
             is_subscribed",
            vec![user_id],
        )?
        .select_with_args(
            "EXISTS (SELECT 1 FROM interesting_messages i WHERE i.message_id = m.message_id AND i.user_id = $n) AS \
             is_interesting",
            vec![user_id],
        )?
        .select_with_args(
            "(SELECT v.vtype FROM votes v WHERE v.message_id = m.message_id AND v.user_id = $n) AS own_vote",
            vec![user_id],
        )?;

    Ok(query)
}

pub async fn mark_messages_read(
    message_ids: &[i64],
    user_id: i64,
    db: impl PgExecutor<'_>,
) -> Result<Vec<i64>, CoreError> {
    if message_ids.is_empty() {
        return Ok(Vec::new());
    }

    sqlx::query_scalar!(
        r#"
        INSERT INTO read_messages (user_id, message_id)
        SELECT $1, UNNEST($2::bigint[])
        ON CONFLICT (message_id, user_id) DO NOTHING
        RETURNING message_id
        "#,
        user_id,
        message_ids
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn mark_message_unread(message_id: i64, user_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM read_messages WHERE message_id = $1 AND user_id = $2", message_id, user_id)
        .execute(db)
        .await?;

    Ok(())
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnreadCount {
    pub threads: i64,
    pub messages: i64,
}

pub async fn count_unread_by_forum(
    vis: &Visibility,
    db: impl PgExecutor<'_>,
) -> Result<HashMap<i64, UnreadCount>, CoreError> {
    let Some(user_id) = vis.user_id else {
        return Ok(HashMap::new());
    };

    let rows = sqlx::query!(
        r#"
        SELECT
            m.forum_id,
            COUNT(DISTINCT m.thread_id) AS "threads!",
            COUNT(*) AS "messages!"
        FROM messages m
        INNER JOIN threads t USING (thread_id)
        WHERE
            m.forum_id = ANY($2)
            AND NOT m.deleted
            AND NOT m.draft
            AND NOT t.archived
            AND NOT EXISTS (SELECT 1 FROM read_messages r WHERE r.message_id = m.message_id AND r.user_id = $1)
            AND NOT EXISTS (SELECT 1 FROM invisible_threads i WHERE i.thread_id = t.thread_id AND i.user_id = $1)
        GROUP BY m.forum_id
        "#,
        user_id,
        &vis.forum_ids
    )
    .fetch_all(db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            (
                row.forum_id,
                UnreadCount {
                    threads: row.threads,
                    messages: row.messages,
                },
            )
        })
        .collect())
}

pub async fn subscribe(user_id: i64, message_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!(
        "INSERT INTO subscriptions (user_id, message_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        user_id,
        message_id
    )
    .execute(db)
    .await?;

    Ok(())
}

pub async fn unsubscribe(user_id: i64, message_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM subscriptions WHERE user_id = $1 AND message_id = $2", user_id, message_id)
        .execute(db)
        .await?;

    Ok(())
}

pub async fn mark_interesting(user_id: i64, message_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!(
        r#"
        INSERT INTO interesting_messages
            (message_id, user_id, created_at, updated_at)
         VALUES
            ($1, $2, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
         ON CONFLICT DO NOTHING
         "#,
        message_id,
        user_id
    )
    .execute(db)
    .await?;

    Ok(())
}

pub async fn unmark_interesting(user_id: i64, message_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM interesting_messages WHERE message_id = $1 AND user_id = $2", message_id, user_id)
        .execute(db)
        .await?;

    Ok(())
}

pub async fn delete_image_references(message_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM messages_media WHERE message_id = $1", message_id)
        .execute(db)
        .await?;

    Ok(())
}

pub async fn add_image_references(
    message_id: i64,
    filenames: &[String],
    db: impl PgExecutor<'_>,
) -> Result<(), CoreError> {
    sqlx::query!(
        "INSERT INTO messages_media (message_id, medium_id) SELECT $1, medium_id FROM media WHERE filename = ANY($2)",
        message_id,
        filenames
    )
    .execute(db)
    .await?;

    Ok(())
}

pub async fn mark_all_read(user_id: i64, forum_ids: &[i64], db: impl PgExecutor<'_>) -> Result<u64, CoreError> {
    let result = sqlx::query!(
        r#"
        INSERT INTO read_messages (message_id, user_id)
        SELECT messages.message_id, $1
        FROM messages
        INNER JOIN threads USING (thread_id)
        WHERE
            messages.forum_id = ANY($2)
            AND NOT threads.archived
            AND NOT messages.deleted
            AND NOT messages.draft
        ON CONFLICT DO NOTHING
        "#,
        user_id,
        forum_ids
    )
    .execute(db)
    .await?;

    Ok(result.rows_affected())
}

pub(crate) async fn subtree_ids(message_id: i64, db: &mut PgConnection) -> Result<Vec<i64>, CoreError> {
    let ids = sqlx::query_scalar!(
        r#"
        WITH RECURSIVE subtree AS (
            SELECT message_id FROM messages WHERE message_id = $1
            UNION ALL
            SELECT m.message_id FROM messages m JOIN subtree s ON m.parent_id = s.message_id
        )
        SELECT message_id AS "message_id!" FROM subtree
        "#,
        message_id
    )
    .fetch_all(db)
    .await?;

    Ok(ids)
}
