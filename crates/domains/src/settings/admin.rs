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

use std::collections::{HashMap, HashSet};

use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use regex::RegexBuilder;
use serde_json::{Map, Value};
use sqlx::{Connection, PgConnection};

use super::{Options, Owner, Settings, date_format, https_url, upsert_options};
use crate::auditing::{self, Act};

pub const ADMIN_KEYS: &[&str] = &[
    "locked",
    "css_ressource",
    "js_ressource",
    "motd",
    "standard_view",
    "sort_threads",
    "pagination",
    "min_message_length",
    "max_message_length",
    "min_tags_per_message",
    "max_tags_per_message",
    "max_image_filesize",
    "editing_enabled",
    "max_editable_age",
    "edit_until_has_answer",
    "archiver_active",
    "archive_by",
    "max_threads",
    "max_messages_per_thread",
    "max_age_deleted",
    "max_age_no_archive",
    "cites_min_age_to_archive",
    "date_format_default",
    "date_format_index",
    "date_format_post",
    "date_format_search",
    "date_format_blog_index",
    "vote_up_value",
    "vote_down_value",
    "accept_value",
    "accept_self_value",
    "nick_black_list",
    "subject_black_list",
    "content_black_list",
    "url_black_list",
    "links_white_list",
    "search_forum_relevance",
    "search_cites_relevance",
];

pub const GLOBAL_ONLY_KEYS: &[&str] = &[
    "max_image_filesize",
    "cites_min_age_to_archive",
    "links_white_list",
    "search_forum_relevance",
    "search_cites_relevance",
];

pub const EMPTY_ALLOWED_KEYS: &[&str] = &[
    "css_ressource",
    "js_ressource",
    "motd",
    "nick_black_list",
    "subject_black_list",
    "content_black_list",
    "url_black_list",
    "links_white_list",
];

const PATTERN_KEYS: &[&str] = &[
    "nick_black_list",
    "subject_black_list",
    "content_black_list",
    "url_black_list",
    "links_white_list",
];

const URL_KEYS: &[&str] = &["css_ressource", "js_ressource"];

const DATE_FORMAT_KEYS: &[&str] = &[
    "date_format_default",
    "date_format_index",
    "date_format_post",
    "date_format_search",
    "date_format_blog_index",
];

const INTEGER_RANGES: &[(&str, i64, i64)] = &[
    ("pagination", 1, 1_000_000),
    ("min_message_length", 0, 1_000_000),
    ("max_message_length", 1, 1_000_000),
    ("min_tags_per_message", 0, 1_000_000),
    ("max_tags_per_message", 1, 1_000_000),
    ("max_image_filesize", 1, 1_000_000),
    ("max_editable_age", 0, 100_000_000),
    ("max_threads", 0, 100_000_000),
    ("max_messages_per_thread", 0, 100_000_000),
    ("max_age_deleted", 0, 100_000_000),
    ("max_age_no_archive", 0, 100_000_000),
    ("cites_min_age_to_archive", 0, 100_000_000),
    ("vote_up_value", -1_000_000, 1_000_000),
    ("vote_down_value", -1_000_000, 1_000_000),
    ("accept_value", -1_000_000, 1_000_000),
    ("accept_self_value", -1_000_000, 1_000_000),
];

const FLOAT_RANGES: &[(&str, f64, f64)] = &[
    ("search_forum_relevance", 0.0, 100.0),
    ("search_cites_relevance", 0.0, 100.0),
];

const MIN_MAX: &[(&str, &str, &str)] = &[
    ("min_message_length", "max_message_length", "Die minimale Beitragslänge darf nicht größer als die maximale sein!"),
    (
        "min_tags_per_message",
        "max_tags_per_message",
        "Die minimale Anzahl Tags darf nicht größer als die maximale sein!",
    ),
];

const REQUIRED: &str = "Bitte geben Sie einen Wert an!";

const CONTROL_KEYS: &[&str] = &["add", "new_key"];

pub fn admin_keys(forum: bool) -> Vec<&'static str> {
    ADMIN_KEYS
        .iter()
        .copied()
        .filter(|key| !forum || !GLOBAL_ONLY_KEYS.contains(key))
        .collect()
}

#[derive(Debug, Clone, Default)]
pub struct AdminInput {
    pub values: HashMap<String, String>,
    pub remove: HashSet<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyMode {
    Explicit,
    Remove,
}

impl AdminInput {
    pub fn from_form(form: Vec<(String, String)>) -> Self {
        let mut input = Self::default();

        for (key, value) in form {
            if key == "remove" {
                input.remove.insert(value);
            } else if !CONTROL_KEYS.contains(&key.as_str()) {
                input.values.insert(key, value);
            }
        }

        input
    }
}

#[derive(Debug, Clone)]
pub struct ParsedOptions {
    pub options: Options,
    pub set: Vec<String>,
    pub removed: Vec<String>,
}

pub fn parse_admin_options(
    input: &AdminInput,
    keys: &[&str],
    fallback: &Options,
    mode: EmptyMode,
) -> Result<ParsedOptions, CoreError> {
    let mut errors = FieldErrors::new();
    let mut valid = Map::new();
    let mut set = Vec::new();
    let mut removed = Vec::new();

    for key in keys {
        if input.remove.contains(*key) {
            removed.push((*key).to_owned());
            continue;
        }

        let Some(raw) = input.values.get(*key) else {
            continue;
        };

        let value = raw.trim();

        if value.is_empty() && mode == EmptyMode::Remove {
            removed.push((*key).to_owned());
            continue;
        }

        if value.is_empty() && !EMPTY_ALLOWED_KEYS.contains(key) {
            errors.add(key, REQUIRED);
            continue;
        }

        let entry = Map::from_iter([((*key).to_owned(), Value::String(value.to_owned()))]);

        if serde_json::from_value::<Options>(Value::Object(entry)).is_err() {
            errors.add(key, "Der Wert ist ungültig!");
            continue;
        }

        valid.insert((*key).to_owned(), Value::String(value.to_owned()));
        set.push((*key).to_owned());
    }

    let options = serde_json::from_value::<Options>(Value::Object(valid))
        .map_err(|error| CoreError::General(format!("could not build options: {error}")))?;

    validate(&mut errors, &options, &set, fallback)?;
    errors.into_result()?;

    Ok(ParsedOptions { options, set, removed })
}

fn validate(errors: &mut FieldErrors, options: &Options, set: &[String], fallback: &Options) -> Result<(), CoreError> {
    let values = to_map(options)?;
    let effective = to_map(&options.or(fallback))?;
    let is_set = |key: &str| set.iter().any(|set_key| set_key == key);

    for (key, min, max) in INTEGER_RANGES {
        let Some(value) = values.get(*key).and_then(Value::as_i64) else {
            continue;
        };

        if value < *min || value > *max {
            errors.add(key, format!("Der Wert muss zwischen {min} und {max} liegen!"));
        }
    }

    for (key, min, max) in FLOAT_RANGES {
        let Some(value) = values.get(*key).and_then(Value::as_f64) else {
            continue;
        };

        if value < *min || value > *max {
            errors.add(key, format!("Der Wert muss zwischen {min} und {max} liegen!"));
        }
    }

    for (min_key, max_key, msg) in MIN_MAX {
        if !is_set(min_key) && !is_set(max_key) {
            continue;
        }

        let min = effective.get(*min_key).and_then(Value::as_i64);
        let max = effective.get(*max_key).and_then(Value::as_i64);

        if let (Some(min), Some(max)) = (min, max)
            && min > max
        {
            errors.add(min_key, *msg);
        }
    }

    for key in DATE_FORMAT_KEYS {
        date_format(errors, key, values.get(*key).and_then(Value::as_str));
    }

    for key in URL_KEYS {
        let value = values
            .get(*key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty());
        https_url(errors, key, value);
    }

    for key in PATTERN_KEYS {
        let Some(lines) = values.get(*key).and_then(Value::as_str) else {
            continue;
        };

        let invalid = lines
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .find(|line| RegexBuilder::new(line).case_insensitive(true).build().is_err());

        if let Some(line) = invalid {
            errors.add(key, format!("Der Ausdruck „{line}“ ist ungültig!"));
        }
    }

    Ok(())
}

fn to_map(options: &Options) -> Result<Map<String, Value>, CoreError> {
    match serde_json::to_value(options) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err(CoreError::General("options must serialize to a map".to_owned())),
    }
}

pub async fn save_admin_options(
    forum_id: Option<i64>,
    parsed: &ParsedOptions,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Settings, CoreError> {
    let keys = admin_keys(forum_id.is_some());
    let values = to_map(&parsed.options)?;

    let set = parsed
        .set
        .iter()
        .filter(|key| keys.contains(&key.as_str()))
        .filter_map(|key| values.get(key).map(|value| (key.clone(), value.clone())))
        .collect::<Map<_, _>>();

    let removed = parsed
        .removed
        .iter()
        .filter(|key| keys.contains(&key.as_str()))
        .cloned()
        .collect::<Vec<_>>();

    let owner = match forum_id {
        Some(forum_id) => Owner::Forum(forum_id),
        None => Owner::Global,
    };

    let mut tx = db.begin().await?;

    let (settings, created) = upsert_options(owner, &removed, Value::Object(set), &mut tx).await?;
    let act = if created { Act::Create } else { Act::Update };

    auditing::audit(&settings, act, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(settings)
}

#[cfg(test)]
mod tests;
