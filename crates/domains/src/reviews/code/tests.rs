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

use super::{Rgb, colors, elements, normalize_language};

#[test]
fn normalizes_colors_from_all_notations() {
    let code = "a { color: #F00; background: rgb(0 128 0); border-color: hsl(240, 100%, 50%); white-space: nowrap; \
                outline: rebeccapurple }\n#header { }";

    assert_eq!(vec![Rgb(255, 0, 0), Rgb(0, 128, 0), Rgb(0, 0, 255), Rgb(0x66, 0x33, 0x99)], colors(code));
    assert_eq!(Some("red"), Rgb(255, 0, 0).name());
}

#[test]
fn counts_only_known_elements() {
    assert_eq!(vec!["p", "em", "dialog"], elements("<p>Hallo <em>Welt</em><my-element></my-element><dialog open>"));
    assert_eq!("javascript", normalize_language("JS"));
}
