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

use super::xml_safe;

#[test]
fn xml_safe_keeps_valid_characters() {
    assert_eq!("Tab\tLF\nCR\r äöü € 🦄 👨‍👩‍👧‍👦", xml_safe("Tab\tLF\nCR\r äöü € 🦄 👨‍👩‍👧‍👦"));
}

#[test]
fn xml_safe_replaces_invalid_characters() {
    assert_eq!("a b c d e", xml_safe("a\u{0}b\u{1b}c\u{fffe}d\u{ffff}e"));
}
