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
use axum::middleware::Next;
use axum::response::Response;
use cf_core::config::Config;
use cf_domains::{AppState, accounts};
use tower_cookies::cookie::SameSite;
use tower_cookies::cookie::time::{OffsetDateTime, SignedDuration};
use tower_cookies::{Cookie, Cookies};
use tower_sessions::Session;

#[cfg(test)]
mod tests;

pub const VALID_DAYS: i64 = 30;
pub const COOKIE_NAME: &str = "remember_me";

pub fn build_cookie(value: String, config: &Config, days: i64) -> Cookie<'static> {
    build_named_cookie(COOKIE_NAME, value, config, days)
}

pub fn build_named_cookie(name: &'static str, value: String, config: &Config, days: i64) -> Cookie<'static> {
    let mut c = Cookie::build((name, value))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(config.secure_cookies)
        .expires(OffsetDateTime::now_utc().saturating_add(SignedDuration::days(days)));

    if let Some(domain) = &config.cookie_domain {
        c = c.domain(domain.clone());
    }

    c.build()
}

pub fn build_readable_cookie(name: &'static str, value: String, config: &Config, days: i64) -> Cookie<'static> {
    let mut c = build_named_cookie(name, value, config, days);
    c.set_http_only(false);
    c
}

pub async fn sign_in(
    State(state): State<AppState>,
    session: Session,
    cookies: Cookies,
    request: Request,
    next: Next,
) -> Response {
    let signed = cookies.signed(&state.config.cookie_key);

    let Some(cookie) = signed.get(COOKIE_NAME) else {
        return next.run(request).await;
    };

    if session.get::<i64>("user_id").await.ok().flatten().is_some() {
        return next.run(request).await;
    }

    let token = cookie.value();

    let info = match accounts::get_info_by_auth_token(token, &state.pool).await {
        Ok(Some(info)) => info,

        Ok(None) => {
            signed.remove(build_cookie(String::new(), &state.config, 0));
            return next.run(request).await;
        }

        Err(e) => {
            tracing::error!(e = ?e, "DB error");
            return next.run(request).await;
        }
    };

    let expires = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * VALID_DAYS);

    match accounts::rotate_auth_token(token, expires, &state.pool).await {
        Ok(token) => {
            let _ = session.insert("user_id", info.user_id).await;
            let _ = session.insert("session_version", info.session_version).await;
            let _ = session.cycle_id().await;

            if let Some(token) = token {
                signed.add(build_cookie(token, &state.config, VALID_DAYS));
            }
        }

        Err(e) => {
            tracing::error!(e = ?e, "error resetting remember_me token");
        }
    }

    next.run(request).await
}
