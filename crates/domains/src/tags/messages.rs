use std::collections::HashMap;

use cf_core::CoreError;
use cf_query_builder::{self as sql, SelectStatement};
use sqlx::PgConnection;

use super::Tag;
use crate::accounts;
use crate::messages::{Message, with_user_flags};
use crate::threads::Thread;
use crate::visibility::Visibility;

const RELATED_SAMPLE: i64 = 1000;

#[derive(Debug, Clone)]
pub struct TaggedMessage {
    pub thread: Thread,
    pub message: Message,
}

#[derive(Debug, Clone)]
pub struct TaggedPage {
    pub messages: Vec<TaggedMessage>,
    pub total: i64,
    pub pages: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RelatedTag {
    #[sqlx(flatten)]
    pub tag: Tag,
    pub shared: i64,
}

fn tagged_messages(tag_id: i64, vis: &Visibility) -> Result<SelectStatement, CoreError> {
    let query = sql::select()
        .from("messages m")
        .inner_join("messages_tags mt", "mt.message_id = m.message_id")
        .and_where_with_args("mt.tag_id = $n", vec![tag_id])?
        .and_where_with_args("m.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

    vis.restrict_messages(query, "m")
}

pub async fn messages_for_tag(
    tag: &Tag,
    vis: &Visibility,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<TaggedPage>, CoreError> {
    let total = tag.num_messages;
    let pages = ((total + per_page - 1) / per_page).max(1);

    if page < 1 || page > pages {
        return Ok(None);
    }

    let query = with_user_flags(tagged_messages(tag.tag_id, vis)?.select("m.*"), vis.user_id)?;

    let mut messages: Vec<Message> = query
        .order_by("mt.message_id DESC")
        .limit(per_page)
        .offset((page - 1) * per_page)
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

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

    let messages = messages
        .into_iter()
        .filter_map(|message| {
            let thread = threads.get(&message.thread_id)?.clone();
            Some(TaggedMessage { thread, message })
        })
        .collect();

    Ok(Some(TaggedPage { messages, total, pages }))
}

pub async fn related_tags(
    tag_id: i64,
    vis: &Visibility,
    limit: i64,
    db: &mut PgConnection,
) -> Result<Vec<RelatedTag>, CoreError> {
    let recent = tagged_messages(tag_id, vis)?
        .select("mt.message_id")
        .select("mt.tag_id")
        .order_by("mt.message_id DESC")
        .limit(RELATED_SAMPLE);

    sql::select()
        .with_cte("recent", recent)?
        .select("t.*")
        .select("COUNT(*) AS shared")
        .from("recent")
        .inner_join("messages_tags other", "other.message_id = recent.message_id AND other.tag_id <> recent.tag_id")
        .inner_join("tags t", "t.tag_id = other.tag_id")
        .group_by("t.tag_id")
        .order_by("shared DESC")
        .order_by("LOWER(t.tag_name)")
        .limit(limit)
        .into_query_as()
        .fetch_all(&mut *db)
        .await
        .map_err(CoreError::from)
}
