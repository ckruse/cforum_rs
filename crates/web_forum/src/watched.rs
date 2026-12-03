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

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::response::{IntoResponse, Redirect, Response};
use cf_domains::paths as domain_paths;

use crate::middlewares::context::Ctx;
use crate::paths;
use crate::views::subnav::Subnav;

#[derive(Template, WebTemplate)]
#[template(path = "watched/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    entry_url: String,
    subnav: Subnav,
}

#[debug_handler]
pub async fn index(ctx: Ctx) -> Response {
    if ctx.current_user.is_some() {
        return Redirect::to(&paths::subscriptions_url(&ctx)).into_response();
    }

    IndexTpl {
        title: "Gemerkte Threads",
        entry_url: domain_paths::thread_entry_url(&ctx.config, None, ":id"),
        subnav: Subnav::default_for(&ctx),
        ctx,
    }
    .into_response()
}
