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

use super::plain;

#[test]
fn renders_plain_text() {
    assert_eq!(
        "lala\n\nba\nbu https://wwwtech.de/\n\nbar foo alt lulu\n",
        plain("# lala\n\n- ba\n- bu <https://wwwtech.de/>\n\nbar ![foo alt](https://wwwtech.de/img \"lulu\")")
    );
}

#[test]
fn survives_deeply_nested_markdown() {
    assert!(plain(&(">".repeat(50_000) + " x")).contains('x'));
}
