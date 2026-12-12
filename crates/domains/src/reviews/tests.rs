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

use super::{available, teaser_year};

#[test]
fn current_year_opens_on_new_years_eve() {
    assert!(!available(2026, 1998, date(2026, 12, 30)));
    assert!(available(2026, 1998, date(2026, 12, 31)));
    assert!(available(2025, 1998, date(2026, 1, 1)));
    assert!(!available(1997, 1998, date(2026, 1, 1)));

    assert_eq!(None, teaser_year(date(2026, 12, 30)));
    assert_eq!(Some(2026), teaser_year(date(2026, 12, 31)));
    assert_eq!(Some(2026), teaser_year(date(2027, 1, 6)));
    assert_eq!(None, teaser_year(date(2027, 1, 7)));
}
