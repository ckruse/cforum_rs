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

use cf_domains::badges::Badge;

use crate::middlewares::context::Ctx;
use crate::views::message::markdown_config;

pub fn description_html(ctx: &Ctx, badge: &Badge) -> Option<String> {
    let text = badge.description.as_deref().map(str::trim).unwrap_or_default();

    if text.is_empty() {
        return None;
    }

    let config = cf_markdown::Config {
        header_start_index: 2,
        ..markdown_config(ctx)
    };
    let doc_id = format!("b-{}", badge.badge_id);

    Some(cf_markdown::render(text, &config, Some(&doc_id), &[]))
}
