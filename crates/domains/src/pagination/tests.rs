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

use super::*;

#[test]
fn page_count_rounds_up_and_is_at_least_one() {
    assert_eq!(page_count(0, 10), 1);
    assert_eq!(page_count(10, 10), 1);
    assert_eq!(page_count(11, 10), 2);
    assert_eq!(page_count(5, 0), 5);
}

#[test]
fn checked_page_count_rejects_pages_out_of_range() {
    assert_eq!(checked_page_count(25, 10, 0), None);
    assert_eq!(checked_page_count(25, 10, 1), Some(3));
    assert_eq!(checked_page_count(25, 10, 3), Some(3));
    assert_eq!(checked_page_count(25, 10, 4), None);
}

#[test]
fn checked_offset_rejects_invalid_and_overflowing_pages() {
    assert_eq!(checked_offset(0, 25), None);
    assert_eq!(checked_offset(i64::MAX, 25), None);
    assert_eq!(checked_offset(3, 25), Some(50));
}
