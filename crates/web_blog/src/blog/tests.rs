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
fn cut_teaser_stops_at_first_paragraph_or_more_marker() {
    let cases = [
        ("<p>one</p>\n<p>two</p>", "<p>one</p>"),
        ("<p> </p>\n<p>one</p>\n<p>two</p>", "\n<p>one</p>"),
        ("<h2>x</h2>\n<!--more-->\n<p>two</p>", "<h2>x</h2>\n"),
        ("<p>one\n<!--more-->\nrest</p>", "<p>one\n"),
        ("<h2>x</h2>", "<h2>x</h2>"),
    ];

    for (html, expected) in cases {
        assert_eq!(expected, cut_teaser(html), "{html}");
    }
}

#[test]
fn numeric_month_maps_to_month_slug() {
    assert_eq!(Some("jan"), numeric_month("1"));
    assert_eq!(Some("dec"), numeric_month("12"));
    assert_eq!(Some("mar"), numeric_month("03"));

    for value in ["0", "13", "jan", "", "-1"] {
        assert_eq!(None, numeric_month(value), "{value}");
    }
}
