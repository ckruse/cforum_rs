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

use cf_domains::profiles::MonthCount;
use pretty_assertions::assert_eq;

use super::*;

#[test]
fn tally_counts_equal_values_highest_first() {
    let values = tally(&[10, -1, 10, 15, 10]);

    let texts = values
        .iter()
        .map(|v| (v.count.as_deref(), v.text.as_str(), v.label.as_str(), v.class))
        .collect::<Vec<_>>();

    assert_eq!(
        vec![
            (None, "+15", "+15 Punkte", "cf-score-up"),
            (Some("3×"), "+10", "3-mal +10 Punkte", "cf-score-up"),
            (None, "−1", "−1 Punkte", "cf-score-down"),
        ],
        texts
    );
}

#[test]
fn months_fill_gaps_with_zero() {
    let counts = [
        MonthCount {
            year: 2023,
            month: 11,
            count: 1234,
        },
        MonthCount {
            year: 2024,
            month: 2,
            count: 2,
        },
    ];

    let months = months(&counts)
        .into_iter()
        .map(|m| (m.datetime, m.name, m.value, m.count))
        .collect::<Vec<_>>();

    assert_eq!(
        vec![
            ("2023-11".to_owned(), "November 2023".to_owned(), 1234, "1.234".to_owned()),
            ("2023-12".to_owned(), "Dezember 2023".to_owned(), 0, "0".to_owned()),
            ("2024-01".to_owned(), "Januar 2024".to_owned(), 0, "0".to_owned()),
            ("2024-02".to_owned(), "Februar 2024".to_owned(), 2, "2".to_owned()),
        ],
        months
    );
}
