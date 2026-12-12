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

mod activity;
mod indexes;
mod overview;
mod queries;
mod tables;
mod warnings;

pub use activity::{Session, sessions};
pub use indexes::{IndexStats, RedundantIndex, indexes, redundant_indexes};
pub use overview::{
    DatabaseStats, Sequence, database_stats, pg_stat_statements_available, pgstattuple_available, sequences,
    stats_reset,
};
pub use queries::{QueryOrder, StatementStats, statements_reset, top_statements};
pub use tables::{
    BloatEstimate, IndexDensity, TableStats, TupleStats, bloat_estimates, index_densities, table_exists, tables,
    tuple_stats,
};
pub use warnings::{Warning, warnings};
