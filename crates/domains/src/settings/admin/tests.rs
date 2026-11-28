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

use cf_core::CoreError;
use pretty_assertions::assert_eq;

use super::*;

fn input(values: &[(&str, &str)], remove: &[&str]) -> AdminInput {
    AdminInput {
        values: values.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
        remove: remove.iter().map(|k| (*k).to_owned()).collect(),
    }
}

fn parse(input: &AdminInput, keys: &[&str], fallback: &Options) -> Result<ParsedOptions, CoreError> {
    parse_admin_options(input, keys, fallback, EmptyMode::Explicit)
}

fn errors(result: Result<ParsedOptions, CoreError>) -> FieldErrors {
    match result {
        Err(CoreError::Validation(errors)) => errors,
        other => panic!("expected validation errors, got {other:?}"),
    }
}

#[test]
fn from_form_separates_remove_and_control_keys() {
    let form = vec![
        ("remove".to_owned(), "pagination".to_owned()),
        ("motd".to_owned(), "a\nb".to_owned()),
        ("add".to_owned(), "1".to_owned()),
        ("new_key".to_owned(), "max_threads".to_owned()),
    ];

    let input = AdminInput::from_form(form);

    assert_eq!(input.values.get("motd").map(String::as_str), Some("a\nb"));
    assert!(input.remove.contains("pagination"));
    assert!(!input.values.contains_key("add"));
    assert!(!input.values.contains_key("new_key"));
}

#[test]
fn admin_keys_hides_global_only_keys_for_forums() {
    assert!(admin_keys(false).contains(&"links_white_list"));
    assert!(!admin_keys(true).contains(&"links_white_list"));
    assert!(admin_keys(true).contains(&"pagination"));
}

#[test]
fn removed_keys_are_removed_and_their_values_ignored() {
    let input = input(&[("pagination", "nonsense"), ("max_threads", "20")], &["pagination"]);

    let parsed = parse(&input, ADMIN_KEYS, &Options::default()).unwrap();

    assert_eq!(parsed.removed, vec!["pagination".to_owned()]);
    assert_eq!(parsed.set, vec!["max_threads".to_owned()]);
    assert_eq!(parsed.options.max_threads, Some(20));
    assert_eq!(parsed.options.pagination, None);
}

#[test]
fn empty_values_are_kept_where_allowed() {
    let input = input(&[("motd", "  "), ("subject_black_list", ""), ("css_ressource", "")], &[]);

    let parsed = parse(&input, ADMIN_KEYS, &Options::default()).unwrap();

    assert_eq!(parsed.options.motd.as_deref(), Some(""));
    assert_eq!(parsed.options.css_ressource.as_deref(), Some(""));
    assert_eq!(parsed.options.subject_black_list, Some(Vec::new()));
}

#[test]
fn empty_values_are_rejected_where_not_allowed() {
    let input = input(&[("pagination", ""), ("standard_view", ""), ("locked", "")], &[]);

    let errors = errors(parse(&input, ADMIN_KEYS, &Options::default()));

    for key in ["pagination", "standard_view", "locked"] {
        assert!(!errors.get(key).is_empty(), "{key}");
    }
}

#[test]
fn invalid_values_are_rejected() {
    let input = input(
        &[
            ("pagination", "0"),
            ("standard_view", "list"),
            ("vote_down_value", "abc"),
            ("date_format_post", "%d.%m.%"),
            ("css_ressource", "http://example.com/a.css"),
            ("url_black_list", "ok\n(unclosed"),
            ("search_forum_relevance", "200"),
        ],
        &[],
    );

    let errors = errors(parse(&input, ADMIN_KEYS, &Options::default()));

    for key in [
        "pagination",
        "standard_view",
        "vote_down_value",
        "date_format_post",
        "css_ressource",
        "url_black_list",
        "search_forum_relevance",
    ] {
        assert!(!errors.get(key).is_empty(), "{key}");
    }
}

#[test]
fn min_greater_than_effective_max_is_rejected() {
    let fallback = Options {
        max_message_length: Some(100),
        ..Options::default()
    };

    let input = input(&[("min_message_length", "200")], &[]);

    let errors = errors(parse(&input, ADMIN_KEYS, &fallback));

    assert!(!errors.get("min_message_length").is_empty());
}

#[test]
fn valid_values_are_parsed() {
    let input = input(
        &[
            ("locked", "yes"),
            ("standard_view", "thread-view"),
            ("archive_by", "oldest_thread"),
            ("search_cites_relevance", "0.5"),
            ("nick_black_list", "foo\n\nbar"),
            ("css_ressource", "https://example.com/a.css"),
        ],
        &[],
    );

    let parsed = parse(&input, ADMIN_KEYS, &Options::default()).unwrap();

    assert_eq!(parsed.options.locked, Some(true));
    assert_eq!(parsed.options.standard_view, Some(crate::settings::StandardView::ThreadView));
    assert_eq!(parsed.options.archive_by, Some(crate::settings::ArchiveBy::OldestThread));
    assert_eq!(parsed.options.search_cites_relevance, Some(0.5));
    assert_eq!(parsed.options.nick_black_list, Some(vec!["foo".to_owned(), "bar".to_owned()]));
}

#[test]
fn keys_outside_the_scope_are_ignored() {
    let input = input(&[("links_white_list", "foo"), ("pagination", "20")], &["search_forum_relevance"]);

    let parsed = parse(&input, &admin_keys(true), &Options::default()).unwrap();

    assert_eq!(parsed.set, vec!["pagination".to_owned()]);
    assert!(parsed.removed.is_empty());
}

#[test]
fn remove_mode_removes_empty_values_instead_of_failing() {
    let input = input(
        &[
            ("pagination", " "),
            ("standard_view", ""),
            ("motd", ""),
            ("max_threads", "7"),
        ],
        &[],
    );

    let parsed = parse_admin_options(&input, ADMIN_KEYS, &Options::default(), EmptyMode::Remove).unwrap();

    let mut removed = parsed.removed.clone();
    removed.sort_unstable();

    assert_eq!(vec!["motd", "pagination", "standard_view"], removed);
    assert_eq!(vec!["max_threads".to_owned()], parsed.set);
}
