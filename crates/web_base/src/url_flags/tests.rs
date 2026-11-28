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
fn url_flags_take_srt_for_signed_in_users_only() {
    assert_eq!(UrlFlags::default(), url_flags(None, true, false));
    assert_eq!(UrlFlags::default(), url_flags(Some("srt=yes"), false, false));

    for query in ["srt=yes", "srt", "p=2&srt=no"] {
        let flags = url_flags(Some(query), true, false);

        assert!(flags.show_read, "{query}");
        assert!(!flags.view_all, "{query}");
    }
}

#[test]
fn url_flags_take_view_all_for_moderators_only() {
    assert_eq!(UrlFlags::default(), url_flags(Some("view_all=yes"), true, false));

    for query in ["view_all=yes", "view_all", "p=2&view_all=no"] {
        let flags = url_flags(Some(query), true, true);

        assert!(flags.view_all, "{query}");
        assert!(!flags.show_read, "{query}");
    }
}
