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

use super::{Part, PartKind, diff};

#[test]
fn diff_merges_neighbouring_words_of_the_same_kind() {
    let parts = diff("eins zwei drei", "eins vier fünf drei");

    assert_eq!(
        vec![
            Part {
                kind: PartKind::Same,
                text: "eins ".to_owned()
            },
            Part {
                kind: PartKind::Removed,
                text: "zwei".to_owned()
            },
            Part {
                kind: PartKind::Added,
                text: "vier fünf".to_owned()
            },
            Part {
                kind: PartKind::Same,
                text: " drei".to_owned()
            },
        ],
        parts
    );
}

#[test]
fn diff_removes_a_single_line_break_of_a_blank_line() {
    let parts = diff("Hallo,\n\n\nText", "Hallo,\n\nText");

    assert_eq!(
        vec![
            Part {
                kind: PartKind::Same,
                text: "Hallo,\n\n".to_owned()
            },
            Part {
                kind: PartKind::Removed,
                text: "\n".to_owned()
            },
            Part {
                kind: PartKind::Same,
                text: "Text".to_owned()
            },
        ],
        parts
    );
}
