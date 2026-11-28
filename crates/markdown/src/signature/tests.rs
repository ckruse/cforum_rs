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
fn splits_off_the_last_signature() {
    assert_eq!(split("a\n\n-- \nsig\n"), ("a\n\n", Some("sig\n")));
    assert_eq!(split("-- \na\n\n-- \nsig\n"), ("-- \na\n\n", Some("sig\n")));
}

#[test]
fn needs_a_block_start() {
    assert_eq!(split("a\n-- \nsig\n"), ("a\n-- \nsig\n", None));
}

#[test]
fn ignores_signatures_in_code_blocks() {
    assert_eq!(split("~~~\n\n-- \nx\n~~~\n"), ("~~~\n\n-- \nx\n~~~\n", None));
}

#[test]
fn needs_the_last_marker() {
    assert_eq!(split("\n-- \na-- \n"), ("\n-- \na-- \n", None));
}

#[test]
fn escapes_block_starts_in_the_signature() {
    assert_eq!(inline_source("- a\n  # b\n\n1. c\n*d*\n"), "\\- a\n\\# b\n1\\. c\n*d*");
}
