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

use pretty_assertions::assert_eq;

use super::{CodeBlock, code_blocks};

#[test]
fn finds_fenced_blocks_with_language() {
    let markdown = "Text\n\n```CSS, good\na { color: #f00; }\n```\n\n> ~~~\n> <p>&amp;</p>\n> ~~~\n\n    indented";

    assert_eq!(
        vec![
            CodeBlock {
                lang: Some("css".to_owned()),
                code: "a { color: #f00; }\n".to_owned(),
            },
            CodeBlock {
                lang: None,
                code: "<p>&amp;</p>\n".to_owned(),
            },
        ],
        code_blocks(markdown)
    );
}
