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

use crate::protect::{self, protect, restore};
use crate::{fixes, options};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeBlock {
    pub lang: Option<String>,
    pub code: String,
}

pub fn code_blocks(markdown: &str) -> Vec<CodeBlock> {
    let markdown = protect::sanitize(markdown);
    let markdown = fixes::manual_fixes(&markdown);
    let body = protect(&markdown, false);

    let arena = Arena::new();
    let root = parse_document(&arena, &body, &options(false));

    root.descendants()
        .filter_map(|node| match &node.data().value {
            NodeValue::CodeBlock(code) if code.fenced => Some(CodeBlock {
                lang: lang(&code.info),
                code: restore(&code.literal).into_owned(),
            }),
            _ => None,
        })
        .collect()
}

fn lang(info: &str) -> Option<String> {
    let lang = info.split(',').next().unwrap_or_default().trim().to_lowercase();

    if lang.is_empty() { None } else { Some(lang) }
}
