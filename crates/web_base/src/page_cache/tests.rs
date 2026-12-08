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
fn classify_blog_paths() {
    let cases = [
        ("/", PageKind::BlogIndex),
        ("/feed/atom", PageKind::BlogFeed),
        ("/archive", PageKind::ArchiveYears),
        ("/tags/html", PageKind::Tag),
        ("/2024/nov", PageKind::BlogArchiveMonth),
        ("/2024/nov/05/slug", PageKind::BlogArticle),
        ("/new", PageKind::Other),
        ("/2024/nov/05/slug/edit", PageKind::Other),
    ];

    for (path, expected) in cases {
        assert_eq!(expected, PageKind::classify_blog(path), "{path}");
    }
}

#[test]
fn classify_help_and_stats() {
    let cases = [
        ("/help", PageKind::Help),
        ("/all/stats", PageKind::Stats),
        ("/unknown/stats", PageKind::Other),
    ];

    for (path, expected) in cases {
        assert_eq!(expected, PageKind::classify(path, &[]), "{path}");
    }
}

#[test]
fn unanswered_varies_by_order_and_page() {
    assert!(DimSet::of(&[Dim::Order, Dim::Page]).is_subset(PageKind::Unanswered.dims()));
}
