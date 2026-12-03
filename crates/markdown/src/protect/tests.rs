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
fn replaces_html_and_entities_without_html() {
    assert_eq!(protect("<b> &amp;", false), format!("{LT}b> {AMP}amp;"));
    assert_eq!(protect("<b> &amp;", true), "<b> &amp;");
}

#[test]
fn keeps_autolinks() {
    assert_eq!(protect("<https://a.de/> <a@b.de>", false), "<https://a.de/> <a@b.de>");
}

#[test]
fn keeps_escaped_characters() {
    assert_eq!(protect("\\< \\& \\~", false), "\\< \\& \\~");
}

#[test]
fn replaces_single_tildes() {
    assert_eq!(protect("~a~ ~~b~~ ~~~", false), format!("{TILDE}a{TILDE} ~~b~~ ~~~"));
}

#[test]
fn restores_the_markers() {
    assert_eq!(restore(&protect("<b> &amp; ~a~", false)), "<b> &amp; ~a~");
    assert_eq!(restore(&protect("\u{2425} \u{2426} \u{2421}", false)), "\u{2425} \u{2426} \u{2421}");
}
