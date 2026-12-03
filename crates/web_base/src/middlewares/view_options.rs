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

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;
use cf_core::config::Config;
use cf_domains::AppState;
use tower_cookies::Cookie;

use crate::middlewares::context::Anonymous;
use crate::middlewares::remember_me::build_named_cookie;
use crate::view_options::{ORDER_COOKIE, READMODE_COOKIE, ViewOptions, cookie, order_str, readmode_str};

const COOKIE_DAYS: i64 = 360;
const X_ROBOTS_TAG: HeaderName = HeaderName::from_static("x-robots-tag");
const NOINDEX: HeaderValue = HeaderValue::from_static("noindex, follow");

pub async fn load(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    let options = ViewOptions::parse(request.uri().query(), request.headers());
    let cookies = pending_cookies(&options, request.headers(), &state.config);
    let noindex = options.has_view_query();

    request.extensions_mut().insert(options);
    let mut response = next.run(request).await;

    if noindex {
        response.headers_mut().insert(X_ROBOTS_TAG, NOINDEX);
    }

    if response.extensions().get::<Anonymous>().is_none() {
        return response;
    }

    for cookie in cookies {
        match HeaderValue::from_str(&cookie.to_string()) {
            Ok(value) => {
                response.headers_mut().append(header::SET_COOKIE, value);
            }

            Err(e) => tracing::warn!(error = ?e, name = cookie.name(), "could not set view option cookie"),
        }
    }

    response
}

fn pending_cookies(options: &ViewOptions, headers: &HeaderMap, config: &Config) -> Vec<Cookie<'static>> {
    let wanted = [
        (ORDER_COOKIE, options.order_from_query().map(order_str)),
        (READMODE_COOKIE, options.readmode_from_query().map(readmode_str)),
    ];

    wanted
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
        .filter(|(name, value)| cookie(headers, name) != Some(*value))
        .map(|(name, value)| build_named_cookie(name, value.to_owned(), config, COOKIE_DAYS))
        .collect()
}
