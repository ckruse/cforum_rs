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

use cf_domains::notifications::Column;
use cf_domains::paths as domain_paths;

use crate::middlewares::context::Ctx;
use crate::paths;
use crate::views::users::SortHeader;

const COLUMNS: [(Column, &str); 2] = [
    (Column::Subject, "Betreff"),
    (Column::CreatedAt, "Erstellungszeitpunkt"),
];

pub fn sort_headers(ctx: &Ctx, current: Column, descending: bool) -> Vec<SortHeader> {
    let base_url = domain_paths::notifications_url(&ctx.config);

    COLUMNS
        .iter()
        .map(|&(column, label)| {
            let active = column == current;
            let next = if active && descending { "asc" } else { "desc" };
            let url =
                paths::with_params(&base_url, &ctx.url_flags, &[("sort", Some(column.as_str())), ("dir", Some(next))]);

            let (aria_sort, state) = match (active, descending) {
                (false, _) => (None, None),
                (true, false) => (Some("ascending"), Some("aufsteigend sortiert")),
                (true, true) => (Some("descending"), Some("absteigend sortiert")),
            };

            SortHeader {
                label,
                url,
                numeric: false,
                aria_sort,
                state,
            }
        })
        .collect()
}
