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

use cf_domains::forums::{MonthTotals, Period};
use cf_domains::profiles::MonthCount;
use jiff::ToSpan;
use jiff::civil::{Date, Weekday};
use jiff_sqlx::DateTime;

use crate::helpers::{self, MONTH_NAMES};

#[cfg(test)]
mod tests;

const THREADS_AND_MESSAGES: &[&str] = &["Threads", "Beiträge"];
const AUTHORS: &[&str] = &["Autoren"];

pub struct Cell {
    pub series: &'static str,
    pub value: i64,
    pub count: String,
}

pub struct StatsMonth {
    pub name: String,
    pub datetime: String,
    pub cells: Vec<Cell>,
}

pub struct Chart {
    pub id: &'static str,
    pub label: &'static str,
    pub series: &'static [&'static str],
    pub description: String,
    pub months: Vec<StatsMonth>,
}

pub struct PeriodView {
    pub id: &'static str,
    pub heading: String,
    pub summary: String,
    pub period: Period,
}

pub fn totals_chart(id: &'static str, totals: &[MonthTotals], first: Date, last: Date) -> Option<Chart> {
    if totals.is_empty() {
        return None;
    }

    let values = totals
        .iter()
        .map(|t| ((t.year, t.month), vec![t.threads, t.messages]))
        .collect();

    chart(id, "Threads und Beiträge pro Monat", THREADS_AND_MESSAGES, &values, first, last)
}

pub fn authors_chart(id: &'static str, counts: &[MonthCount], first: Date, last: Date) -> Option<Chart> {
    if counts.is_empty() {
        return None;
    }

    let values = counts.iter().map(|c| ((c.year, c.month), vec![c.count])).collect();

    chart(id, "Autoren pro Monat", AUTHORS, &values, first, last)
}

fn chart(
    id: &'static str,
    label: &'static str,
    series: &'static [&'static str],
    values: &HashMap<(i32, i32), Vec<i64>>,
    first: Date,
    last: Date,
) -> Option<Chart> {
    let months = months_between(values, series, first, last);
    let (first_month, last_month) = (months.first()?, months.last()?);

    Some(Chart {
        id,
        label,
        series,
        description: format!(
            "{label} von {} bis {}, höchstens {} in einem Monat",
            first_month.name,
            last_month.name,
            maxima(&months, series)
        ),
        months,
    })
}

pub fn months_between(
    values: &HashMap<(i32, i32), Vec<i64>>,
    series: &'static [&'static str],
    first: Date,
    last: Date,
) -> Vec<StatsMonth> {
    let mut months = Vec::new();
    let mut month = first.first_of_month();

    while month <= last {
        let (year, mon) = (i32::from(month.year()), i32::from(month.month()));
        let counts = values.get(&(year, mon));

        months.push(StatsMonth {
            name: format!("{} {year}", MONTH_NAMES[(mon - 1) as usize]),
            datetime: format!("{year:04}-{mon:02}"),
            cells: series
                .iter()
                .enumerate()
                .map(|(index, series)| {
                    let value = counts.and_then(|c| c.get(index)).copied().unwrap_or(0);

                    Cell {
                        series,
                        value,
                        count: helpers::number(&value),
                    }
                })
                .collect(),
        });

        let Ok(next) = month.checked_add(1.month()) else {
            break;
        };
        month = next;
    }

    months
}

fn maxima(months: &[StatsMonth], series: &[&str]) -> String {
    let max = |index: usize| {
        months
            .iter()
            .filter_map(|m| m.cells.get(index))
            .map(|c| c.value)
            .max()
            .unwrap_or(0)
    };

    if series.len() == 1 {
        return helpers::number(&max(0));
    }

    series
        .iter()
        .enumerate()
        .map(|(index, name)| format!("{} {name}", helpers::number(&max(index))))
        .collect::<Vec<_>>()
        .join(" und ")
}

pub fn summary(period: &Period) -> String {
    format!(
        "{} in {} von {}",
        counted(period.messages, "ein Beitrag", "Beiträge"),
        counted(period.threads, "einem Thread", "Threads"),
        counted(period.authors, "einem Autor", "Autoren"),
    )
}

fn counted(count: i64, one: &str, many: &str) -> String {
    if count == 1 {
        one.to_owned()
    } else {
        format!("{} {many}", helpers::number(&count))
    }
}

pub fn weekday(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "Montag",
        Weekday::Tuesday => "Dienstag",
        Weekday::Wednesday => "Mittwoch",
        Weekday::Thursday => "Donnerstag",
        Weekday::Friday => "Freitag",
        Weekday::Saturday => "Samstag",
        Weekday::Sunday => "Sonntag",
    }
}

pub fn intro(forum_name: Option<&str>, created_at: Option<&DateTime>) -> String {
    let created = created_at
        .map(|created| helpers::format_date(created, Some("%d.%m.%Y")))
        .unwrap_or_default();

    match forum_name {
        Some(name) => format!("Das Forum „{name}“ wurde am {created} erstellt und enthält"),
        None => format!("Das älteste Forum wurde am {created} erstellt. Alle Foren enthalten"),
    }
}
