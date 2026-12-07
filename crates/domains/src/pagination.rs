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

#[cfg(test)]
mod tests;

pub fn page_count(total: i64, per_page: i64) -> i64 {
    let per_page = per_page.max(1);
    ((total + per_page - 1) / per_page).max(1)
}

pub fn checked_page_count(total: i64, per_page: i64, page: i64) -> Option<i64> {
    let pages = page_count(total, per_page);
    (1..=pages).contains(&page).then_some(pages)
}

pub fn checked_offset(page: i64, per_page: i64) -> Option<i64> {
    if page < 1 {
        return None;
    }

    (page - 1).checked_mul(per_page)
}
