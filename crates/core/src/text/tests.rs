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

use super::{normalize_name, normalize_newlines};

#[test]
fn converts_crlf_to_lf() {
    assert_eq!("a\nb\n", normalize_newlines("a\r\nb\r\n"));
}

#[test]
fn converts_lone_cr_to_lf() {
    assert_eq!("a\nb\n\nc", normalize_newlines("a\rb\r\n\rc"));
}

#[test]
fn normalizes_names() {
    assert_eq!("ckruse Max", normalize_name("\u{a0} ck\u{ad}ru\u{200b}se \u{a0}\u{3000} Max\t"));
}
