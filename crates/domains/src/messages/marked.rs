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

use super::{Message, MessagePage, with_threads, with_user_flags};
use crate::pagination::checked_page_count;
use crate::search::finder::{self, Filter};
use crate::visibility::Visibility;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkedList {
    Interesting,
    Subscribed,
}

impl MarkedList {
    fn join(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Interesting => ("interesting_messages x", "x.message_id = m.message_id", "x.user_id = $n"),
            Self::Subscribed => ("subscriptions x", "x.message_id = m.message_id", "x.user_id = $n"),
        }
    }
}

fn marked_query(
    list: MarkedList,
    user_id: i64,
    vis: &Visibility,
    search: Option<&Filter>,
) -> Result<SelectStatement, CoreError> {
    let (table, on, user_condition) = list.join();

    let query = sql::select()
        .from("messages m")
        .inner_join(table, on)
        .and_where_with_args(user_condition, vec![user_id])?
        .and_where_with_args("m.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

    let query = match search {
        Some(filter) => finder::apply_conditions(
            query.inner_join("search_documents d", "d.reference_id = m.message_id"),
            filter,
            "d",
        )?,
        None => query,
    };

    vis.restrict_messages(query, "m")
}

pub async fn marked_messages(
    list: MarkedList,
    user_id: i64,
    vis: &Visibility,
    search: Option<&Filter>,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<MessagePage>, CoreError> {
    let total: i64 = marked_query(list, user_id, vis, search)?
        .select("COUNT(*)")
        .into_query_scalar()
        .fetch_one(&mut *db)
        .await?;

    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let messages: Vec<Message> =
        with_user_flags(marked_query(list, user_id, vis, search)?.select("m.*"), Some(user_id))?
            .order_by("m.created_at DESC")
            .order_by("m.message_id DESC")
            .limit(per_page)
            .offset((page - 1) * per_page)
            .into_query_as()
            .fetch_all(&mut *db)
            .await?;

    let messages = with_threads(messages, db).await?;

    Ok(Some(MessagePage { messages, total, pages }))
}
