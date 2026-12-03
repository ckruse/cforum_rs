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

fn messages(errors: &FieldErrors, field: &str) -> Vec<String> {
    errors.get(field).into_iter().map(str::to_owned).collect()
}

#[test]
fn required_rejects_missing_value() {
    let mut errors = FieldErrors::new();
    required(&mut errors, "name", None, "fehlt");
    assert_eq!(messages(&errors, "name"), vec!["fehlt"]);
}

#[test]
fn required_rejects_empty_and_blank_values() {
    let mut errors = FieldErrors::new();
    required(&mut errors, "a", Some(""), "fehlt");
    required(&mut errors, "b", Some("   "), "fehlt");
    assert_eq!(messages(&errors, "a"), vec!["fehlt"]);
    assert_eq!(messages(&errors, "b"), vec!["fehlt"]);
}

#[test]
fn required_accepts_present_value() {
    let mut errors = FieldErrors::new();
    required(&mut errors, "name", Some("foo"), "fehlt");
    assert!(errors.is_empty());
}

#[test]
fn min_length_skips_missing_and_empty_values() {
    let mut errors = FieldErrors::new();
    min_length(&mut errors, "pw", None, 12, "zu kurz");
    min_length(&mut errors, "pw", Some(""), 12, "zu kurz");
    min_length(&mut errors, "pw", Some("  "), 12, "zu kurz");
    assert!(errors.is_empty());
}

#[test]
fn min_length_counts_chars_not_bytes() {
    let mut errors = FieldErrors::new();
    min_length(&mut errors, "pw", Some("äöü"), 3, "zu kurz");
    assert!(errors.is_empty());

    min_length(&mut errors, "pw", Some("äö"), 3, "zu kurz");
    assert_eq!(messages(&errors, "pw"), vec!["zu kurz"]);
}

#[test]
fn max_length_skips_missing_and_empty_values() {
    let mut errors = FieldErrors::new();
    max_length(&mut errors, "name", None, 2, "zu lang");
    max_length(&mut errors, "name", Some(""), 2, "zu lang");
    assert!(errors.is_empty());
}

#[test]
fn max_length_rejects_too_long_value() {
    let mut errors = FieldErrors::new();
    max_length(&mut errors, "name", Some("abc"), 3, "zu lang");
    assert!(errors.is_empty());

    max_length(&mut errors, "name", Some("abcd"), 3, "zu lang");
    assert_eq!(messages(&errors, "name"), vec!["zu lang"]);
}

#[test]
fn max_length_rejects_too_long_whitespace() {
    let mut errors = FieldErrors::new();
    max_length(&mut errors, "name", Some("    "), 3, "zu lang");
    assert_eq!(messages(&errors, "name"), vec!["zu lang"]);
}

#[test]
fn confirmation_skips_missing_value() {
    let mut errors = FieldErrors::new();
    confirmation(&mut errors, "pw_confirmation", None, None, "stimmt nicht");
    confirmation(&mut errors, "pw_confirmation", Some(""), Some("foo"), "stimmt nicht");
    assert!(errors.is_empty());
}

#[test]
fn confirmation_rejects_missing_confirmation() {
    let mut errors = FieldErrors::new();
    confirmation(&mut errors, "pw_confirmation", Some("geheim"), None, "stimmt nicht");
    confirmation(&mut errors, "pw_confirmation", Some("geheim"), Some(""), "stimmt nicht");
    assert_eq!(messages(&errors, "pw_confirmation"), vec!["stimmt nicht", "stimmt nicht"]);
}

#[test]
fn confirmation_rejects_mismatch() {
    let mut errors = FieldErrors::new();
    confirmation(&mut errors, "pw_confirmation", Some("geheim"), Some("geheim2"), "stimmt nicht");
    assert_eq!(messages(&errors, "pw_confirmation"), vec!["stimmt nicht"]);
}

#[test]
fn confirmation_accepts_match() {
    let mut errors = FieldErrors::new();
    confirmation(&mut errors, "pw_confirmation", Some("geheim"), Some("geheim"), "stimmt nicht");
    assert!(errors.is_empty());
}

#[test]
fn email_format_skips_missing_and_empty_values() {
    let mut errors = FieldErrors::new();
    email_format(&mut errors, "email", None, "ungültig");
    email_format(&mut errors, "email", Some(""), "ungültig");
    assert!(errors.is_empty());
}

#[test]
fn email_format_accepts_plausible_addresses() {
    let mut errors = FieldErrors::new();
    for email in ["foo@example.org", "foo.bar+baz@sub.example.de", "ä@bücher.de"] {
        email_format(&mut errors, "email", Some(email), "ungültig");
    }
    assert!(errors.is_empty());
}

#[test]
fn email_format_rejects_implausible_addresses() {
    for email in [
        "foo",
        "@example.org",
        "foo@",
        "foo@example",
        "foo@bar@example.org",
        "foo@.example.org",
        "foo bar@example.org",
    ] {
        let mut errors = FieldErrors::new();
        email_format(&mut errors, "email", Some(email), "ungültig");
        assert_eq!(messages(&errors, "email"), vec!["ungültig"], "{email}");
    }
}

fn url_errors(value: &str) -> Vec<String> {
    let mut errors = FieldErrors::new();
    url_format(&mut errors, "url", Some(value), "schema", "ungültig");
    messages(&errors, "url")
}

#[test]
fn url_format_accepts_http_and_https() {
    assert!(url_errors("http://example.com").is_empty());
    assert!(url_errors("https://example.com/foo?bar").is_empty());
}

#[test]
fn url_format_skips_blank_values() {
    let mut errors = FieldErrors::new();
    url_format(&mut errors, "url", None, "schema", "ungültig");
    url_format(&mut errors, "url", Some(" "), "schema", "ungültig");
    assert!(errors.is_empty());
}

#[test]
fn url_format_rejects_other_schemes() {
    assert_eq!(url_errors("ftp://example.com"), vec!["schema"]);
    assert_eq!(url_errors("javascript:alert(1)"), vec!["schema"]);
}

#[test]
fn url_format_rejects_invalid_urls() {
    assert_eq!(url_errors("example.com"), vec!["ungültig"]);
    assert_eq!(url_errors("http://"), vec!["ungültig"]);
}

fn denylist_errors(value: &str, patterns: &[&str]) -> Vec<String> {
    let patterns = patterns.iter().map(|p| p.to_string()).collect::<Vec<_>>();
    let mut errors = FieldErrors::new();
    denylist(&mut errors, "content", Some(value), &patterns, "Spam");
    messages(&errors, "content")
}

#[test]
fn denylist_matches_case_insensitive() {
    assert_eq!(denylist_errors("Billige VIAGRA hier", &["viagra"]), vec!["Spam"]);
}

#[test]
fn denylist_accepts_values_without_match() {
    assert!(denylist_errors("Frage zu CSS", &["viagra", "casino"]).is_empty());
}

#[test]
fn denylist_skips_empty_and_invalid_patterns() {
    assert!(denylist_errors("Frage zu CSS", &["", "  ", "(unclosed"]).is_empty());
}

#[test]
fn required_rejects_invisible_values() {
    let mut errors = FieldErrors::new();
    required(&mut errors, "a", Some("\u{200B}\u{200B}"), "fehlt");
    required(&mut errors, "b", Some("\u{FEFF} \u{2060}"), "fehlt");
    assert_eq!(messages(&errors, "a"), vec!["fehlt"]);
    assert_eq!(messages(&errors, "b"), vec!["fehlt"]);
}

#[test]
fn min_length_ignores_format_characters() {
    let mut errors = FieldErrors::new();
    min_length(&mut errors, "a", Some("ab\u{200B}\u{200B}"), 4, "zu kurz");
    min_length(&mut errors, "b", Some("ab c"), 3, "zu kurz");
    assert_eq!(messages(&errors, "a"), vec!["zu kurz"]);
    assert!(messages(&errors, "b").is_empty());
}

#[test]
fn max_length_counts_format_characters() {
    let mut errors = FieldErrors::new();
    max_length(&mut errors, "a", Some("abc\u{200B}"), 3, "zu lang");
    assert_eq!(messages(&errors, "a"), vec!["zu lang"]);
}
