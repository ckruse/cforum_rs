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

use comrak::nodes::NodeValue;
use comrak::{Arena, parse_document};

use crate::protect::{protect, restore};
use crate::{fixes, options};

#[cfg(test)]
mod tests;

pub fn image_sources(markdown: &str) -> Vec<String> {
    let markdown = fixes::manual_fixes(markdown);
    let body = protect(&markdown, false);

    let arena = Arena::new();
    let root = parse_document(&arena, &body, &options(false));

    root.descendants()
        .filter_map(|node| match &node.data().value {
            NodeValue::Image(link) => Some(restore(&link.url).into_owned()),
            _ => None,
        })
        .collect()
}
