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

fn all_flags() -> UrlFlags {
    UrlFlags {
        view_all: true,
        show_read: true,
    }
}

#[test]
fn flags_come_first_in_a_fixed_order() {
    assert_eq!("/all?view_all=yes&srt=yes", with_params("/all", &all_flags(), &[]));
    assert_eq!("/all?view_all=yes&srt=yes&p=2", with_params("/all", &all_flags(), &[("p", Some("2"))]));
}

#[test]
fn params_replace_and_remove_flags() {
    assert_eq!("/all?view_all=yes&srt=no", with_params("/all", &all_flags(), &[("srt", Some("no"))]));
    assert_eq!("/all?view_all=yes", with_params("/all", &all_flags(), &[("srt", None)]));
    assert_eq!("/all", with_params("/all", &all_flags(), &[("srt", None), ("view_all", None), ("p", None)]));
}

#[test]
fn existing_query_and_fragment_are_kept() {
    let flags = UrlFlags {
        view_all: false,
        show_read: true,
    };

    assert_eq!("/all?unread=yes&srt=yes", with_params("/all?unread=yes", &flags, &[]));
    assert_eq!("/all/foo/42?srt=yes#m42", with_params("/all/foo/42#m42", &flags, &[]));
}

#[test]
fn values_are_encoded() {
    assert_eq!("/all?q=a+b%26c", with_params("/all", &UrlFlags::default(), &[("q", Some("a b&c"))]));
}

#[test]
fn repeated_params_are_kept() {
    assert_eq!(
        "/search?s%5B%5D=1&s%5B%5D=2",
        with_params("/search", &UrlFlags::default(), &[("s[]", Some("1")), ("s[]", Some("2"))])
    );
}
