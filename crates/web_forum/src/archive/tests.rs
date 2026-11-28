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
fn parse_year_accepts_digits_only() {
    assert_eq!(Some(2005), parse_year("2005"));

    for invalid in ["", "20x5", "-1", "2005_1", "99999999999"] {
        assert_eq!(None, parse_year(invalid), "{invalid}");
    }
}

#[test]
fn parse_month_accepts_lowercase_names() {
    assert_eq!(Some(1), parse_month("jan"));
    assert_eq!(Some(12), parse_month("dec"));

    for invalid in ["", "01", "Jan", "foo", "january"] {
        assert_eq!(None, parse_month(invalid), "{invalid}");
    }
}
