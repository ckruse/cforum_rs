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

fn utc(year: i16, month: i8, day: i8, hour: i8) -> DateTime {
    date(year, month, day).at(hour, 0, 0, 0).into()
}

#[test]
fn month_bounds_in_winter() {
    assert_eq!(Some((utc(2023, 12, 31, 23), utc(2024, 1, 31, 23))), month_bounds(2024, 1));
}

#[test]
fn month_bounds_across_dst_change() {
    assert_eq!(Some((utc(2024, 2, 29, 23), utc(2024, 3, 31, 22))), month_bounds(2024, 3));
}

#[test]
fn month_bounds_in_december() {
    assert_eq!(Some((utc(2024, 11, 30, 23), utc(2024, 12, 31, 23))), month_bounds(2024, 12));
}

#[test]
fn month_bounds_reject_invalid_months() {
    assert_eq!(None, month_bounds(2024, 0));
    assert_eq!(None, month_bounds(2024, 13));
}

#[test]
fn months_between_crosses_years() {
    assert_eq!(
        vec![date(2023, 11, 1), date(2023, 12, 1), date(2024, 1, 1), date(2024, 2, 1)],
        months_between(date(2023, 11, 1), date(2024, 2, 1))
    );
}

#[test]
fn months_between_a_single_month() {
    assert_eq!(vec![date(2024, 5, 1)], months_between(date(2024, 5, 1), date(2024, 5, 1)));
}

#[test]
fn months_between_empty_when_reversed() {
    assert_eq!(Vec::<Date>::new(), months_between(date(2024, 5, 1), date(2024, 4, 1)));
}

#[test]
fn local_month_uses_berlin_time() {
    assert_eq!(date(2024, 2, 1), local_month(date(2024, 1, 31).at(23, 30, 0, 0).into()));
    assert_eq!(date(2024, 1, 1), local_month(date(2024, 1, 31).at(22, 30, 0, 0).into()));
}
