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

use cf_domains::threads::ThreadQuery;
use cf_domains::visibility::{Deleted, Visibility};

use crate::middlewares::context::Ctx;

pub fn base_query(ctx: &Ctx) -> ThreadQuery {
    let forum_ids = if let Some(forum) = ctx.current_forum.as_deref() {
        vec![forum.forum_id]
    } else {
        ctx.visible_forums.iter().map(|f| f.forum_id).collect()
    };

    ThreadQuery::new()
        .forums(forum_ids)
        .user_id(ctx.current_user.as_ref().map(|u| u.user_id))
        .view_all_forums(ctx.view_all_forum_ids())
        .deleted(Deleted::ShowWithReason)
}

pub fn visibility(ctx: &Ctx) -> Visibility {
    let forum_ids = if let Some(forum) = ctx.current_forum.as_deref() {
        vec![forum.forum_id]
    } else {
        ctx.visible_forums.iter().map(|f| f.forum_id).collect()
    };

    Visibility {
        forum_ids,
        user_id: ctx.current_user.as_ref().map(|u| u.user_id),
        view_all_forum_ids: ctx.view_all_forum_ids(),
        deleted: Deleted::Hide,
    }
}

pub fn list_forum_ids(ctx: &Ctx) -> Vec<i64> {
    if let Some(forum) = ctx.current_forum.as_deref() {
        vec![forum.forum_id]
    } else {
        ctx.visible_forums
            .iter()
            .filter(|f| f.visible)
            .map(|f| f.forum_id)
            .collect()
    }
}
