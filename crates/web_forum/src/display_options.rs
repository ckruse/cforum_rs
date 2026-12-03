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

use axum::debug_handler;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::config::Config;
use cf_web_base::form::Form;
use cf_web_base::middlewares::remember_me::build_readable_cookie;
use serde::Deserialize;
use tower_cookies::Cookies;

use crate::middlewares::context::Ctx;
use crate::paths;
use crate::return_url::return_url;
use crate::view_options::{ORDER_COOKIE, READMODE_COOKIE};

const COOKIE_DAYS: i64 = 360;
const READMODES: [&str; 2] = ["thread", "nested"];
const ORDERS: [&str; 3] = ["ascending", "descending", "newest-first"];

#[derive(Debug, Default, Deserialize)]
pub struct DisplayParams {
    #[serde(default)]
    readmode: Option<String>,
    #[serde(default)]
    order: Option<String>,
    #[serde(default)]
    return_to: Option<String>,
}

fn store(cookies: &Cookies, config: &Config, name: &'static str, value: Option<&str>, allowed: &[&str]) {
    match value {
        Some("") => cookies.remove(build_readable_cookie(name, String::new(), config, 0)),
        Some(value) if allowed.contains(&value) => {
            cookies.add(build_readable_cookie(name, value.to_owned(), config, COOKIE_DAYS));
        }
        _ => {}
    }
}

#[debug_handler]
pub async fn update(ctx: Ctx, headers: HeaderMap, cookies: Cookies, Form(params): Form<DisplayParams>) -> Response {
    store(&cookies, &ctx.config, READMODE_COOKIE, params.readmode.as_deref(), &READMODES);
    store(&cookies, &ctx.config, ORDER_COOKIE, params.order.as_deref(), &ORDERS);

    let fallback = paths::forum_url(&ctx, None);
    let url = return_url(&ctx.config, &ctx.visible_forums, &headers, params.return_to.as_deref(), &fallback, None);

    Redirect::to(&url).into_response()
}
