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

use jiff::civil::Date;

use crate::helpers::MONTH_NAMES;

#[cfg(test)]
mod tests;

pub struct ArchiveMonth {
    pub short: &'static str,
    pub rest: &'static str,
    pub url: Option<String>,
}

pub struct ArchiveYear {
    pub year: i16,
    pub months: Vec<ArchiveMonth>,
}

pub fn archive_years(months: &[Date], url: impl Fn(i16, u8) -> String) -> Vec<ArchiveYear> {
    group_years(months)
        .into_iter()
        .map(|(year, with_threads)| ArchiveYear {
            year,
            months: (1..=12)
                .map(|month| {
                    let (short, rest) = split_month_name(MONTH_NAMES[usize::from(month - 1)]);
                    let url = if with_threads.contains(&month) {
                        Some(url(year, month))
                    } else {
                        None
                    };

                    ArchiveMonth { short, rest, url }
                })
                .collect(),
        })
        .collect()
}

fn month_of(date: &Date) -> u8 {
    date.month().unsigned_abs()
}

fn group_years(months: &[Date]) -> Vec<(i16, Vec<u8>)> {
    let mut years: Vec<(i16, Vec<u8>)> = Vec::new();

    for date in months {
        match years.iter_mut().find(|(year, _)| *year == date.year()) {
            Some((_, list)) => list.push(month_of(date)),
            None => years.push((date.year(), vec![month_of(date)])),
        }
    }

    years.sort_by_key(|(year, _)| std::cmp::Reverse(*year));

    for (_, list) in &mut years {
        list.sort_unstable();
        list.dedup();
    }

    years
}

fn split_month_name(name: &'static str) -> (&'static str, &'static str) {
    let split = name.char_indices().nth(3).map_or(name.len(), |(idx, _)| idx);
    name.split_at(split)
}
