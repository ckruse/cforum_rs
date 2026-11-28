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

use std::collections::HashMap;

use cf_domains::accounts::User;
use cf_domains::messages::MessageWithThread;
use cf_domains::paths as domain_paths;
use cf_domains::profiles::{Column, MonthCount, ScoreEntry};
use cf_domains::settings::{self, Options};
use url::Url;

use crate::helpers::{self, MONTH_NAMES};
use crate::middlewares::context::Ctx;
use crate::paths;
use crate::views::message::markdown_config;
use crate::views::threads::ThreadListBuilder;

#[cfg(test)]
mod tests;

const COLUMNS: [(Column, &str, bool); 4] = [
    (Column::Username, "Benutzername", false),
    (Column::Score, "Punkte", true),
    (Column::Activity, "Aktivität in den letzten 30 Tagen", true),
    (Column::CreatedAt, "Registriert seit", false),
];

pub struct SortHeader {
    pub label: &'static str,
    pub url: String,
    pub numeric: bool,
    pub aria_sort: Option<&'static str>,
    pub state: Option<&'static str>,
}

pub fn sort_headers(ctx: &Ctx, term: &str, current: Column, descending: bool) -> Vec<SortHeader> {
    let base_url = domain_paths::users_url(&ctx.config);
    let term = if term.is_empty() { None } else { Some(term) };

    COLUMNS
        .iter()
        .map(|&(column, label, numeric)| {
            let active = column == current;
            let next = if active && !descending { "desc" } else { "asc" };
            let url = paths::with_params(
                &base_url,
                &ctx.url_flags,
                &[("s", term), ("sort", Some(column.as_str())), ("dir", Some(next))],
            );

            let (aria_sort, state) = match (active, descending) {
                (false, _) => (None, None),
                (true, false) => (Some("ascending"), Some("aufsteigend sortiert")),
                (true, true) => (Some("descending"), Some("absteigend sortiert")),
            };

            SortHeader {
                label,
                url,
                numeric,
                aria_sort,
                state,
            }
        })
        .collect()
}

pub fn message_headers(
    builder: &ThreadListBuilder<'_>,
    entries: &[MessageWithThread],
    id_prefix: &'static str,
) -> Vec<String> {
    entries
        .iter()
        .map(|entry| {
            builder
                .message_header(&entry.thread, &entry.message, false)
                .with_id_prefix(id_prefix)
                .to_string()
        })
        .collect()
}

pub struct ScoreValue {
    pub count: Option<String>,
    pub text: String,
    pub label: String,
    pub class: &'static str,
}

pub fn tally(values: &[i32]) -> Vec<ScoreValue> {
    let mut counted: Vec<(i32, usize)> = Vec::new();

    for &value in values {
        match counted.iter_mut().find(|(v, _)| *v == value) {
            Some((_, count)) => *count += 1,
            None => counted.push((value, 1)),
        }
    }

    counted.sort_by_key(|&(value, _)| std::cmp::Reverse(value));

    counted
        .into_iter()
        .map(|(value, count)| score_value(value, count))
        .collect()
}

fn score_value(value: i32, count: usize) -> ScoreValue {
    let text = match value {
        v if v > 0 => format!("+{v}"),
        v if v < 0 => format!("−{}", v.unsigned_abs()),
        _ => "0".to_owned(),
    };

    let label = if count > 1 {
        format!("{count}-mal {text} Punkte")
    } else {
        format!("{text} Punkte")
    };

    ScoreValue {
        count: if count > 1 { Some(format!("{count}×")) } else { None },
        text,
        label,
        class: if value < 0 { "cf-score-down" } else { "cf-score-up" },
    }
}

pub struct ScoreRow {
    pub values: Vec<ScoreValue>,
    pub header: Option<String>,
}

pub fn score_rows(builder: &ThreadListBuilder<'_>, scores: &[ScoreEntry]) -> Vec<ScoreRow> {
    let mut groups: Vec<(Option<i64>, Vec<&ScoreEntry>)> = Vec::new();

    for score in scores {
        let message_id = score.message.as_ref().map(|entry| entry.message.message_id);

        match groups.iter_mut().find(|(id, _)| id.is_some() && *id == message_id) {
            Some((_, group)) => group.push(score),
            None => groups.push((message_id, vec![score])),
        }
    }

    groups
        .into_iter()
        .map(|(_, group)| {
            let values = group.iter().filter_map(|score| score.value).collect::<Vec<_>>();
            let header = group[0].message.as_ref().map(|entry| {
                builder
                    .message_header(&entry.thread, &entry.message, false)
                    .with_id_prefix("punkte-")
                    .to_string()
            });

            ScoreRow {
                values: tally(&values),
                header,
            }
        })
        .collect()
}

pub fn score_list_rows(builder: &ThreadListBuilder<'_>, entries: &[ScoreEntry]) -> Vec<ScoreRow> {
    entries
        .iter()
        .enumerate()
        .map(|(i, entry)| ScoreRow {
            values: tally(entry.value.as_slice()),
            header: entry.message.as_ref().map(|message| {
                builder
                    .message_header(&message.thread, &message.message, false)
                    .with_id_prefix(format!("s{i}-"))
                    .to_string()
            }),
        })
        .collect()
}

pub struct Month {
    pub name: String,
    pub datetime: String,
    pub value: i64,
    pub count: String,
}

pub fn months(counts: &[MonthCount]) -> Vec<Month> {
    let (Some(first), Some(last)) = (counts.first(), counts.last()) else {
        return Vec::new();
    };

    months_between(counts, (first.year, first.month), (last.year, last.month))
}

pub fn months_between(counts: &[MonthCount], first: (i32, i32), last: (i32, i32)) -> Vec<Month> {
    let mut months = Vec::new();
    let (mut year, mut month) = first;

    while (year, month) <= last {
        let value = counts
            .iter()
            .find(|c| c.year == year && c.month == month)
            .map_or(0, |c| c.count);

        months.push(Month {
            name: format!("{} {year}", MONTH_NAMES[(month - 1) as usize]),
            datetime: format!("{year:04}-{month:02}"),
            value,
            count: helpers::number(&value),
        });

        if month == 12 {
            year += 1;
            month = 1;
        } else {
            month += 1;
        }
    }

    months
}

pub fn chart_description(months: &[Month]) -> String {
    let (Some(first), Some(last)) = (months.first(), months.last()) else {
        return String::new();
    };

    let max = months.iter().map(|m| m.value).max().unwrap_or(0);

    format!(
        "Neue Beiträge pro Monat von {} bis {}, höchstens {} in einem Monat",
        first.name,
        last.name,
        helpers::number(&max)
    )
}

pub fn linkable_url(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
}

pub fn description_html(ctx: &Ctx, user_id: i64, text: &str) -> Option<String> {
    let text = text.trim();

    if text.is_empty() {
        return None;
    }

    let doc_id = format!("u-{user_id}");

    Some(cf_markdown::render(text, &markdown_config(ctx), Some(&doc_id), &[]))
}

pub fn profile_values(user: &User, options: &Options) -> HashMap<String, String> {
    let mut values = settings::option_values(options, settings::USER_KEYS);
    values.insert("username".to_owned(), user.username.clone());
    values.insert("user_email".to_owned(), user.email.clone().unwrap_or_default());

    values
}

pub fn submitted_values(form: Vec<(String, String)>) -> HashMap<String, String> {
    form.into_iter()
        .map(|(key, value)| (key, value.replace("\r\n", "\n")))
        .collect()
}
