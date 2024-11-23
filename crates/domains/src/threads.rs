use std::collections::HashMap;

use cf_core::CoreError;
use cf_query_builder as sql;
use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};
use sqlx::{PgExecutor, PgPool};

use crate::messages::Message;
use crate::settings::{OpenClose, SortOrder, SortThreads};
use crate::visibility::Visibility;
use crate::{accounts, messages, tags};

pub mod tree;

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
    let query = visible_threads(vis)?.and_where_with_args("t.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

    filter_unanswered(query, vis)?
        .order_by("t.sticky DESC")
        .order_by("t.created_at DESC")
        .order_by("t.thread_id DESC")
        .limit(limit)
        .into_query_as()
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

fn filter_unanswered(query: sql::SelectStatement, vis: &Visibility) -> Result<sql::SelectStatement, CoreError> {
    let query = query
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

    Ok(query)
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

#[derive(Debug, Clone)]
pub struct ListOptions {
    pub hide_read: bool,
    pub unanswered: bool,

    pub page: Option<i64>,
    pub per_page: Option<i64>,
    pub use_paging: bool,
    pub order: Option<SortThreads>,

    pub visibility: Visibility,
}

#[derive(Debug, Clone)]
pub struct ThreadPage {
    pub threads: Vec<Thread>,
    pub total: i64,
    pub pages: i64,
    pub per_page: i64,
}

const DEFAULT_THREADS_LIMIT: i64 = 50;

fn list_query(opts: &ListOptions) -> Result<sql::SelectStatement, CoreError> {
    let vis = &opts.visibility;
    let mut query = visible_threads(vis)?.and_where_with_args("t.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

    if opts.unanswered {
        query = filter_unanswered(query, vis)?;
    }

    if !opts.hide_read || vis.view_all {
        return Ok(query);
    }

    let Some(user_id) = vis.user_id else {
        return Ok(query);
    };

    Ok(query.and_where_with_args(
        r#"
        EXISTS (
            SELECT 1
            FROM messages um
            WHERE
                um.thread_id = t.thread_id
                AND NOT um.deleted
                AND (NOT um.draft OR um.user_id = $n)
                AND NOT EXISTS (SELECT 1 FROM read_messages r WHERE r.message_id = um.message_id AND r.user_id = $n)
        )
        "#,
        vec![user_id, user_id],
    )?)
}

pub async fn list_threads(opts: ListOptions, db: &PgPool) -> Result<Option<ThreadPage>, CoreError> {
    let order = match opts.order.unwrap_or(SortThreads::NewestFirst) {
        SortThreads::Ascending => "t.created_at ASC, t.thread_id ASC",
        SortThreads::Descending => "t.created_at DESC, t.thread_id DESC",
        SortThreads::NewestFirst => "t.latest_message DESC, t.thread_id DESC",
    };

    let sticky_threads: Vec<Thread> = list_query(&opts)?
        .order_by(order)
        .and_where("t.sticky = true")
        .into_query_as()
        .fetch_all(db)
        .await?;

    let page = opts.page.unwrap_or(1);
    let mut q = list_query(&opts)?.order_by(order).and_where("t.sticky = false");

    let (total, pages, per_page) = if opts.use_paging {
        let mut limit = opts.per_page.unwrap_or(DEFAULT_THREADS_LIMIT) - sticky_threads.len() as i64;
        if limit <= 0 {
            limit = DEFAULT_THREADS_LIMIT;
        }

        let total: i64 = sql::select()
            .with_cte("base", list_query(&opts)?.and_where("t.sticky = false"))?
            .select("COUNT(*)")
            .from("base")
            .into_query_scalar()
            .fetch_one(db)
            .await?;

        let pages = ((total + limit - 1) / limit).max(1);
        if page > pages {
            return Ok(None);
        }

        q = q.limit(limit).offset((page - 1) * limit);

        (Some(total), pages, Some(limit))
    } else {
        if page > 1 {
            return Ok(None);
        }

        (None, 1, None)
    };

    let threads: Vec<Thread> = q.into_query_as().fetch_all(db).await?;
    let total = total.unwrap_or(threads.len() as i64);
    let per_page = per_page.unwrap_or(total);

    let mut threads = [sticky_threads, threads].concat();

    load_messages(&mut threads, &opts.visibility, db).await?;
    load_tags(&mut threads, db).await?;

    Ok(Some(ThreadPage {
        threads,
        total,
        pages,
        per_page,
    }))
}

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
