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

fn find<'a>(sections: &'a [SectionView], key: &str) -> Option<&'a FieldView> {
    sections
        .iter()
        .flat_map(|section| section.fields.iter())
        .find(|field| field.key == key)
}

fn options(json: serde_json::Value) -> Options {
    serde_json::from_value(json).unwrap()
}

#[test]
fn every_admin_key_has_a_field() {
    let mut keys = SECTIONS
        .iter()
        .flat_map(|section| section.fields.iter().map(|field| field.key))
        .collect::<Vec<_>>();
    let mut expected = ADMIN_KEYS.to_vec();

    keys.sort_unstable();
    expected.sort_unstable();

    assert_eq!(expected, keys);
}

#[test]
fn global_form_shows_all_fields_empty_with_default_notes() {
    let state = FormState::stored(Scope::Global, None);
    let sections = sections(&state, &Options::default());
    let pagination = find(&sections, "pagination").unwrap();
    let view = find(&sections, "standard_view").unwrap();

    assert!(find(&sections, "links_white_list").is_some());
    assert_eq!("", pagination.value);
    assert_eq!("Standard: „50“", pagination.note);
    assert!(!pagination.removable);
    assert_eq!("Standard („Verschachtelte Ansicht“)", view.placeholder);
}

#[test]
fn forum_form_shows_only_stored_overrides() {
    let stored = options(serde_json::json!({"pagination": 10, "subject_black_list": ""}));
    let global = options(serde_json::json!({"pagination": 30}));
    let state = FormState::stored(Scope::Forum, Some(&stored));

    let sections = sections(&state, &global);
    let pagination = find(&sections, "pagination").unwrap();
    let subjects = find(&sections, "subject_black_list").unwrap();

    assert!(find(&sections, "motd").is_none());
    assert_eq!(2, sections.iter().map(|section| section.fields.len()).sum::<usize>());
    assert_eq!("10", pagination.value);
    assert_eq!("global: „30“", pagination.note);
    assert!(pagination.removable);
    assert_eq!("", subjects.value);
}

#[test]
fn added_fields_start_empty() {
    let global = options(serde_json::json!({"pagination": 30, "standard_view": "thread-view"}));
    let mut state = FormState::stored(Scope::Forum, None);

    state.add("pagination");
    state.add("standard_view");
    state.add("links_white_list");
    state.add("unknown");

    let sections = sections(&state, &global);
    let pagination = find(&sections, "pagination").unwrap();
    let view = find(&sections, "standard_view").unwrap();

    assert_eq!("", pagination.value);
    assert_eq!("", view.value);
    assert_eq!("– bitte wählen –", view.placeholder);
    assert!(find(&sections, "links_white_list").is_none());
}

#[test]
fn addable_lists_missing_forum_keys_with_global_values() {
    let stored = options(serde_json::json!({"pagination": 10}));
    let global = options(serde_json::json!({"max_threads": 99}));
    let state = FormState::stored(Scope::Forum, Some(&stored));

    let groups = addable(&state, &global);
    let choices = groups.iter().flat_map(|group| group.choices.iter()).collect::<Vec<_>>();

    assert!(choices.iter().all(|choice| choice.key != "pagination"));
    assert!(choices.iter().all(|choice| choice.key != "links_white_list"));
    assert!(
        choices
            .iter()
            .any(|choice| choice.label == "Maximale Anzahl Threads (global: „99“)")
    );
}

#[test]
fn addable_is_empty_for_the_global_form() {
    let state = FormState::stored(Scope::Global, None);

    assert!(addable(&state, &Options::default()).is_empty());
}

#[test]
fn long_values_are_shortened() {
    assert_eq!("„a, b“", display(Kind::Lines, "a\n\nb"));
    assert!(display(Kind::LongText, &"x".repeat(100)).ends_with(" …“"));
    assert_eq!("„ja“", display(Kind::YesNo, "yes"));
    assert_eq!("leer", display(Kind::Lines, ""));
}
