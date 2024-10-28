use std::collections::HashMap;

use cf_core::CoreError;
use cf_query_builder as sql;
use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};
use sqlx::{PgExecutor, PgPool};

use crate::messages::Message;
use crate::settings::OpenClose;
use crate::visibility::Visibility;
use crate::{accounts, messages};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub struct Flags {
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub no_archive: bool,
}

#[derive(Clone, Debug, sqlx::FromRow)]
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

    #[sqlx(default)]
    pub open_state: Option<OpenClose>,

    #[sqlx(skip)]
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Order {
    Ascending,
    Descending,
    #[default]
    NewestFirst,
}

impl Order {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ascending => "ascending",
            Self::Descending => "descending",
            Self::NewestFirst => "newest-first",
        }
    }
}

impl std::fmt::Display for Order {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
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
}

pub fn visible_threads(vis: &Visibility) -> Result<sql::SelectStatement, CoreError> {
    Ok(thread_query(vis)?.and_where("NOT t.archived"))
}

fn thread_query(vis: &Visibility) -> Result<sql::SelectStatement, CoreError> {
    let query = sql::select()
        .select("t.*")
        .from("threads t")
        .inner_join("messages root", "root.message_id = t.message_id");

    let query = vis.restrict_messages(query, "root")?;

    let Some(user_id) = vis.user_id else {
        return Ok(query);
    };

    let query = query.select_with_args(
        "(SELECT o.state FROM opened_closed_threads o WHERE o.thread_id = t.thread_id AND o.user_id = $n) AS \
         open_state",
        vec![user_id],
    )?;

    if vis.view_all {
        return Ok(query);
    }

    Ok(query.and_where_with_args(
        "NOT EXISTS (SELECT 1 FROM invisible_threads i WHERE i.thread_id = t.thread_id AND i.user_id = $n)",
        vec![user_id],
    )?)
}

pub async fn latest_per_forum(
    vis: &Visibility,
    per_forum: i64,
    db: impl PgExecutor<'_>,
) -> Result<Vec<Thread>, CoreError> {
    let inner = visible_threads(vis)?
        .and_where("t.forum_id = f.forum_id")
        .order_by("t.latest_message DESC")
        .order_by("t.thread_id DESC")
        .limit(per_forum);

    sql::select()
        .select("t.*")
        .from("forums f")
        .cross_join_lateral(inner, "t")?
        .and_where_with_args("f.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?
        .order_by("t.latest_message DESC")
        .order_by("t.thread_id DESC")
        .into_query_as()
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

pub async fn unanswered(vis: &Visibility, limit: i64, db: impl PgExecutor<'_>) -> Result<Vec<Thread>, CoreError> {
    let query = visible_threads(vis)?
        .and_where_with_args("t.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?
        .and_where("NOT root.deleted")
        .and_where(
            r#"
            NOT (
                CASE
                WHEN root.flags ? 'no-answer-admin' THEN root.flags->>'no-answer-admin' = 'yes'
                ELSE COALESCE(root.flags->>'no-answer' = 'yes', false)
                END
            )
            "#,
        );

    let query = match (vis.view_all, vis.user_id) {
        (true, _) => query.and_where(
            r#"
            NOT EXISTS (
                SELECT 1
                FROM messages a
                WHERE
                    a.thread_id = t.thread_id
                    AND a.parent_id IS NOT NULL
            )
            "#,
        ),

        (false, Some(user_id)) => query.and_where_with_args(
            r#"
            NOT EXISTS (
                SELECT 1
                FROM messages a
                WHERE
                    a.thread_id = t.thread_id
                    AND a.parent_id IS NOT NULL
                    AND NOT a.deleted
                    AND (NOT a.draft OR a.user_id = $n)
                )
            "#,
            vec![user_id],
        )?,

        (false, None) => query.and_where(
            r#"
            NOT EXISTS (
                SELECT 1
                FROM messages a
                WHERE
                    a.thread_id = t.thread_id
                    AND a.parent_id IS NOT NULL
                    AND NOT a.deleted
                    AND NOT a.draft
            )
            "#,
        ),
    };

    query
        .order_by("t.sticky DESC")
        .order_by("t.created_at DESC")
        .order_by("t.thread_id DESC")
        .limit(limit)
        .into_query_as()
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

pub async fn list_by_tid(tid: i64, vis: &Visibility, db: impl PgExecutor<'_>) -> Result<Vec<Thread>, CoreError> {
    thread_query(vis)?
        .and_where_with_args("t.tid = $n", vec![tid])?
        .and_where_with_args("t.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?
        .order_by("t.created_at DESC")
        .order_by("t.thread_id DESC")
        .into_query_as()
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

pub async fn find_by_message_id(
    message_id: i64,
    vis: &Visibility,
    db: impl PgExecutor<'_>,
) -> Result<Option<Thread>, CoreError> {
    let query = thread_query(vis)?
        .inner_join("messages m", "m.thread_id = t.thread_id")
        .and_where_with_args("m.message_id = $n", vec![message_id])?
        .and_where_with_args("t.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

    vis.restrict_messages(query, "m")?
        .into_query_as()
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn load_messages(threads: &mut [Thread], vis: &Visibility, db: &PgPool) -> Result<(), CoreError> {
    let thread_ids = threads.iter().map(|t| t.thread_id).collect::<Vec<_>>();
    let messages = messages::list_for_threads(&thread_ids, vis, db).await?;

    let mut user_ids = messages.iter().filter_map(|m| m.user_id).collect::<Vec<_>>();
    user_ids.sort_unstable();
    user_ids.dedup();

    let authors = accounts::load_authors(&user_ids, db).await?;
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
