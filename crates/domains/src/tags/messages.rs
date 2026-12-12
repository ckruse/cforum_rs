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

use cf_core::CoreError;
use cf_query_builder::{self as sql, SelectStatement};
use sqlx::PgConnection;

use super::Tag;
use crate::messages::{Message, MessageWithThread, with_threads, with_user_flags};
use crate::visibility::Visibility;

const RELATED_SAMPLE: i64 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagCursor {
    Latest,
    Before(i64),
    After(i64),
}

#[derive(Debug)]
pub struct TaggedMessages {
    pub messages: Vec<MessageWithThread>,
    pub older: Option<i64>,
    pub newer: Option<i64>,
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
    cursor: TagCursor,
    limit: i64,
    db: &mut PgConnection,
) -> Result<TaggedMessages, CoreError> {
    let query = with_user_flags(tagged_messages(tag.tag_id, vis)?.select("m.*"), vis.user_id)?;

    let query = match cursor {
        TagCursor::Latest => query.order_by("mt.message_id DESC"),
        TagCursor::Before(id) => query
            .and_where_with_args("mt.message_id < $n", vec![id])?
            .order_by("mt.message_id DESC"),
        TagCursor::After(id) => query
            .and_where_with_args("mt.message_id > $n", vec![id])?
            .order_by("mt.message_id ASC"),
    };

    let mut messages: Vec<Message> = query.limit(limit + 1).into_query_as().fetch_all(&mut *db).await?;

    let wanted = usize::try_from(limit).unwrap_or_default();
    let more = messages.len() > wanted;
    messages.truncate(wanted);

    if let TagCursor::After(_) = cursor {
        messages.reverse();
    }

    let first = messages.first().map(|message| message.message_id);
    let last = messages.last().map(|message| message.message_id);

    let (older, newer) = match cursor {
        TagCursor::Latest => (if more { last } else { None }, None),
        TagCursor::Before(_) => (if more { last } else { None }, first),
        TagCursor::After(_) => (last, if more { first } else { None }),
    };

    let messages = with_threads(messages, db).await?;

    Ok(TaggedMessages { messages, older, newer })
}

pub async fn thread_tags(vis: &Visibility, db: &mut PgConnection) -> Result<Vec<Tag>, CoreError> {
    let query = sql::select()
        .select("tg.tag_id, tg.tag_name, tg.slug, tg.suggest, COUNT(*) AS num_messages")
        .from("threads t")
        .inner_join("messages m", "m.message_id = t.message_id")
        .inner_join("messages_tags mt", "mt.message_id = m.message_id")
        .inner_join("tags tg", "tg.tag_id = mt.tag_id")
        .and_where_with_args("t.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

    vis.restrict_messages(query, "m")?
        .group_by("tg.tag_id")
        .order_by("LOWER(tg.tag_name)")
        .into_query_as()
        .fetch_all(&mut *db)
        .await
        .map_err(CoreError::from)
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
