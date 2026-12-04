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
use crate::messages::{Message, MessagePage, with_threads, with_user_flags};
use crate::pagination::checked_page_count;
use crate::visibility::Visibility;

const RELATED_SAMPLE: i64 = 1000;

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
) -> Result<Option<MessagePage>, CoreError> {
    let total: i64 = tagged_messages(tag.tag_id, vis)?
        .select("COUNT(*)")
        .into_query_scalar()
        .fetch_one(&mut *db)
        .await?;

    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let query = with_user_flags(tagged_messages(tag.tag_id, vis)?.select("m.*"), vis.user_id)?;

    let messages: Vec<Message> = query
        .order_by("mt.message_id DESC")
        .limit(per_page)
        .offset((page - 1) * per_page)
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    let messages = with_threads(messages, db).await?;

    Ok(Some(MessagePage { messages, total, pages }))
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
