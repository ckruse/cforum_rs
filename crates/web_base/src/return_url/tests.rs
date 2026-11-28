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
use pretty_assertions::assert_eq;

use super::*;

const FALLBACK: &str = "http://localhost:4001/all";

fn url(headers: &HeaderMap, return_to: Option<&str>, anchor: Option<&str>) -> String {
    return_url(&cf_fixtures::config(), &[], headers, return_to, FALLBACK, anchor)
}

fn referer(value: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::REFERER, HeaderValue::from_str(value).unwrap());
    headers
}

#[test]
fn local_return_to_is_kept_with_query() {
    let target = "http://localhost:4001/all/unanswered?unread=yes&p=2";

    assert_eq!(target, url(&HeaderMap::new(), Some(target), None));
}

#[test]
fn anchor_is_appended_or_replaces_fragment() {
    assert_eq!(
        "http://localhost:4001/all?p=2#t42",
        url(&HeaderMap::new(), Some("http://localhost:4001/all?p=2"), Some("t42"))
    );
    assert_eq!(
        "http://localhost:4001/all#t42",
        url(&HeaderMap::new(), Some("http://localhost:4001/all#t1"), Some("t42"))
    );
}

#[test]
fn foreign_or_malformed_return_to_is_rejected() {
    for target in [
        "https://evil.example/",
        "//evil.example/all",
        "/all",
        "javascript:alert(1)",
        "http://localhost:40011/all",
        "http://localhost:4001.evil.example/all",
        "http://localhost:4001/\\evil.example",
        "http://localhost:4001/all\r\nX-Foo: bar",
    ] {
        assert_eq!(FALLBACK, url(&HeaderMap::new(), Some(target), None), "{target}");
    }
}

#[test]
fn referer_is_used_when_return_to_is_missing_or_invalid() {
    let headers = referer("http://localhost:4001/all?unread=yes");

    assert_eq!("http://localhost:4001/all?unread=yes", url(&headers, None, None));
    assert_eq!("http://localhost:4001/all?unread=yes#t1", url(&headers, Some("https://evil.example/"), Some("t1")));
}

#[test]
fn foreign_referer_falls_back() {
    let headers = referer("https://evil.example/all");

    assert_eq!("http://localhost:4001/all#t1", url(&headers, None, Some("t1")));
}
