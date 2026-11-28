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

use cf_domains::page_cache::etag;
use pretty_assertions::assert_eq;

use super::*;

const STORED_AT: i64 = 1_700_000_000;
const STORED_AT_HTTP: &str = "Tue, 14 Nov 2023 22:13:20 GMT";

fn meta() -> PageMeta {
    PageMeta {
        stored_at: STORED_AT,
        max_age: None,
        etag: etag(b"page"),
    }
}

fn conditional(if_none_match: Option<&str>, if_modified_since: Option<&str>) -> Conditional {
    let mut headers = HeaderMap::new();

    if let Some(value) = if_none_match {
        headers.insert(header::IF_NONE_MATCH, HeaderValue::from_str(value).unwrap());
    }

    if let Some(value) = if_modified_since {
        headers.insert(header::IF_MODIFIED_SINCE, HeaderValue::from_str(value).unwrap());
    }

    Conditional::new(&headers)
}

#[test]
fn if_none_match_compares_weakly() {
    let tag = opaque_tag(&meta().etag);
    let weak = format!("W/{tag}");
    let list = format!("\"other\", {weak}");

    let cases = [
        (tag.as_str(), true),
        (weak.as_str(), true),
        (list.as_str(), true),
        ("*", true),
        ("\"other\"", false),
        ("W/\"other\"", false),
    ];

    for (value, expected) in cases {
        assert_eq!(expected, conditional(Some(value), None).matches(&meta()), "{value}");
    }
}

#[test]
fn if_none_match_takes_precedence_over_if_modified_since() {
    assert!(!conditional(Some("\"other\""), Some(STORED_AT_HTTP)).matches(&meta()));
}

#[test]
fn if_modified_since_compares_with_stored_at() {
    let cases = [
        (STORED_AT_HTTP, true),
        ("Tue, 14 Nov 2023 22:13:21 GMT", true),
        ("Tue, 14 Nov 2023 22:13:19 GMT", false),
        ("yesterday", false),
    ];

    for (value, expected) in cases {
        assert_eq!(expected, conditional(None, Some(value)).matches(&meta()), "{value}");
    }
}

#[test]
fn no_conditional_headers_never_match() {
    assert!(!conditional(None, None).matches(&meta()));
}

#[test]
fn cache_control_depends_on_max_age() {
    assert_eq!(HeaderValue::from_static("max-age=86400"), cache_control(Some(86_400)));
    assert_eq!(HeaderValue::from_static("no-cache"), cache_control(None));
}
