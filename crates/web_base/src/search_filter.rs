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

use std::sync::Arc;

use cf_domains::AppState;
use cf_domains::search::finder::Filter;
use cf_domains::search::query;
use cf_domains::search::sections::{self, SearchSection};
use serde::Deserialize;

use crate::middlewares::context::Ctx;

pub const TERM: &str = "search[term]";

#[derive(Debug, Default, Deserialize)]
pub struct ListSearchParams {
    #[serde(rename = "search[term]", default)]
    pub term: String,
}

pub fn visible_sections(state: &AppState, ctx: &Ctx) -> Vec<Arc<SearchSection>> {
    sections::visible_sections(&state.search_sections(), &ctx.visible_forums)
}

pub fn list_filter(state: &AppState, ctx: &Ctx, term: &str) -> Option<Filter> {
    let term = term.trim();

    if term.is_empty() {
        return None;
    }

    Some(Filter {
        query: query::parse(term),
        sections: sections::forum_section_ids(&visible_sections(state, ctx)),
        start: None,
        end: None,
    })
}
