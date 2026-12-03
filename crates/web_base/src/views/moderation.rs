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

use cf_domains::moderation_queue::{EntryWithMessage, report_reason};
use cf_domains::paths as domain_paths;

use crate::middlewares::context::Ctx;
use crate::paths;
use crate::views::message::PostingBuilder;

#[derive(Debug)]
pub struct EntryView {
    pub entry_id: i64,
    pub message_id: i64,
    pub posting: String,
    pub flagged: String,
    pub reported: i32,
    pub solved: Option<Solved>,
    pub solve_url: Option<String>,
}

#[derive(Debug)]
pub struct Solved {
    pub closer: String,
    pub closer_url: Option<String>,
    pub closer_avatar: Option<String>,
    pub action: &'static str,
    pub resolution: Option<String>,
}

pub fn entry_view(ctx: &Ctx, item: &EntryWithMessage, return_to: &str, with_solve_link: bool) -> EntryView {
    let EntryWithMessage { entry, message, closer } = item;
    let thread = &message.thread;
    let message = &message.message;

    let posting = PostingBuilder::new(ctx, thread, message, message.message_id, return_to)
        .without_controls()
        .with_deleted_body()
        .posting(message, None, 2, true)
        .to_string();

    let solved = if entry.cleared {
        Some(Solved {
            closer: entry.closer_name.clone().unwrap_or_default(),
            closer_url: entry.closer_id.map(|id| paths::user_url(ctx, id)),
            closer_avatar: domain_paths::avatar_url(&ctx.config, closer.as_deref()),
            action: entry.resolution_action.map(|a| a.label()).unwrap_or_default(),
            resolution: entry.resolution.clone().filter(|r| !r.trim().is_empty()),
        })
    } else {
        None
    };

    let solve_url = if with_solve_link && !entry.cleared {
        Some(domain_paths::moderation_entry_url(&ctx.config, entry.moderation_queue_entry_id))
    } else {
        None
    };

    EntryView {
        entry_id: entry.moderation_queue_entry_id,
        message_id: message.message_id,
        posting,
        flagged: format!("Dieser Beitrag wurde gemeldet: {}", report_reason(entry)),
        reported: entry.reported,
        solved,
        solve_url,
    }
}
