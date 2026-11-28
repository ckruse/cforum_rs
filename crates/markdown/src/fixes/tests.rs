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

use super::*;

#[test]
fn separates_quote_level_changes_by_blank_lines_at_the_lower_level() {
    assert_eq!(manual_fixes("a\n> b\n> > c\n> d\ne"), "a\n\n> b\n> \n> > c\n> \n> d\n\ne\n");
}

#[test]
fn treats_lines_of_only_non_breaking_spaces_as_blank_outside_code() {
    assert_eq!(manual_fixes("a\n\u{a0} \n> \u{a0}\nb"), "a\n\n\n>\n\nb\n");
    assert_eq!(manual_fixes("~~~\n\u{a0}\n~~~"), "~~~\n\u{a0}\n~~~\n");
    assert_eq!(manual_fixes("\u{a0}a"), "\u{a0}a\n");
}

#[test]
fn puts_a_blank_line_before_the_signature() {
    assert_eq!(manual_fixes("Gruß\n-- \nSig"), "Gruß\n\n-- \nSig\n");
}

#[test]
fn splits_lines_like_javascript() {
    assert_eq!(split_lines("a\r\nb\rc\n"), vec!["a", "b", "c", ""]);
}
