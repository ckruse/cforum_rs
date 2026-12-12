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

pub mod assets;
pub mod csp;
pub mod error;
pub mod form;
pub mod helpers;
pub mod identity;
pub mod image_upload;
pub mod message_input;
pub mod message_targets;
pub mod middlewares;
pub mod moka_store;
pub mod page_cache;
pub mod paths;
pub mod return_url;
pub mod robots;
pub mod search_filter;
pub mod session_store;
pub mod share;
pub mod spam;
pub mod telemetry;
pub mod thread_queries;
pub mod url_flags;
pub mod view_options;
pub mod views;

pub use moka_store::MokaStore;
pub use session_store::{DynSessionStore, PostgresStore};

pub const SESSION_COOKIE: &str = "cforum_session";
