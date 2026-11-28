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

use jiff::civil::date;
use pretty_assertions::assert_eq;

use super::*;

#[test]
fn group_years_newest_year_first_months_ascending() {
    let months = [date(2024, 3, 1), date(2024, 1, 1), date(2023, 12, 1), date(2025, 7, 1)];

    assert_eq!(vec![(2025, vec![7]), (2024, vec![1, 3]), (2023, vec![12])], group_years(&months));
}

#[test]
fn split_month_name_after_three_chars() {
    assert_eq!(("Jan", "uar"), split_month_name("Januar"));
    assert_eq!(("Mär", "z"), split_month_name("März"));
    assert_eq!(("Mai", ""), split_month_name("Mai"));
}

#[test]
fn archive_years_lists_all_months_and_links_only_those_with_threads() {
    let years = archive_years(&[date(2024, 3, 1)], |year, month| format!("/{year}/{month}"));

    assert_eq!(1, years.len());
    assert_eq!(2024, years[0].year);
    assert_eq!(12, years[0].months.len());
    assert_eq!(None, years[0].months[0].url);
    assert_eq!(Some("/2024/3".to_owned()), years[0].months[2].url);
}
