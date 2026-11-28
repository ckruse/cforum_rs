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

use cf_domains::messages::versions::{Compared, Part, PartKind};

use crate::middlewares::context::Ctx;
use crate::{helpers, paths};

const LINE_BREAK_MARKER: &str = "↵";

pub struct PartView {
    pub kind: PartKind,
    pub text: String,
}

impl PartView {
    pub fn added(&self) -> bool {
        self.kind == PartKind::Added
    }

    pub fn removed(&self) -> bool {
        self.kind == PartKind::Removed
    }
}

fn part_view(part: Part) -> PartView {
    let text = match part.kind {
        PartKind::Same => part.text,
        PartKind::Removed => part.text.replace('\n', LINE_BREAK_MARKER),
        PartKind::Added => part.text.replace('\n', &format!("{LINE_BREAK_MARKER}\n")),
    };

    PartView { kind: part.kind, text }
}

pub struct StandView {
    pub anchor: String,
    pub subject: String,
    pub subject_diff: Vec<PartView>,
    pub content: Vec<PartView>,
    pub unchanged: bool,
    pub verb: &'static str,
    pub author: String,
    pub author_url: Option<String>,
    pub date: String,
    pub datetime: String,
    pub delete_url: Option<String>,
}

pub fn stand_view(ctx: &Ctx, compared: Compared, delete_url: Option<String>) -> StandView {
    let Compared {
        stand,
        subject,
        content,
        unchanged,
    } = compared;

    let anchor = match stand.version_id {
        Some(id) => format!("version-{id}"),
        None => "version-current".to_owned(),
    };

    let verb = if stand.original {
        "verfasst von"
    } else {
        "bearbeitet von"
    };

    StandView {
        anchor,
        subject: stand.subject,
        subject_diff: subject.into_iter().map(part_view).collect(),
        content: content.into_iter().map(part_view).collect(),
        unchanged,
        verb,
        author: stand.author,
        author_url: stand.user_id.map(|id| paths::user_url(ctx, id)),
        date: helpers::posting_date_post(ctx, &stand.written_at),
        datetime: helpers::iso_datetime(&stand.written_at),
        delete_url,
    }
}
