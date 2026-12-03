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

use axum::http::HeaderValue;

use super::*;

fn cookies(value: &'static str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::COOKIE, HeaderValue::from_static(value));
    headers
}

#[test]
fn has_view_query_is_false_without_params() {
    assert!(!ViewOptions::parse(None, &HeaderMap::new()).has_view_query());
    assert!(!ViewOptions::parse(Some("p=2"), &HeaderMap::new()).has_view_query());
}

#[test]
fn has_view_query_is_true_for_query_params() {
    assert!(ViewOptions::parse(Some("rm=thread"), &HeaderMap::new()).has_view_query());
    assert!(ViewOptions::parse(Some("order=ascending"), &HeaderMap::new()).has_view_query());
    assert!(ViewOptions::parse(Some("rm=thread"), &cookies("cf_readmode=thread")).has_view_query());
}

#[test]
fn has_view_query_is_false_for_cookies() {
    assert!(!ViewOptions::parse(None, &cookies("cf_readmode=thread; cf_order=ascending")).has_view_query());
}
