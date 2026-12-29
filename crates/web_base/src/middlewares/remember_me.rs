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

const RENEWED_AT_KEY: &str = "remember_renewed_at";
const RENEW_INTERVAL_SECS: i64 = 24 * 60 * 60;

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

async fn recently_renewed(session: &Session) -> bool {
    let renewed_at: Option<i64> = session.get(RENEWED_AT_KEY).await.unwrap_or(None);

    renewed_at.is_some_and(|renewed_at| jiff::Timestamp::now().as_second() - renewed_at < RENEW_INTERVAL_SECS)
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

    let signed_in = session.get::<i64>("user_id").await.ok().flatten().is_some();

    if signed_in && recently_renewed(&session).await {
        return next.run(request).await;
    }

    let token = cookie.value();
    let now = jiff::Timestamp::now();
    let expires = now + jiff::SignedDuration::from_hours(24 * VALID_DAYS);

    match accounts::renew_auth_token(token, expires, &state.pool).await {
        Ok(Some(info)) => {
            if !signed_in {
                let _ = session.insert("user_id", info.user_id).await;
                let _ = session.insert("session_version", info.session_version).await;
                let _ = session.cycle_id().await;
            }

            let _ = session.insert(RENEWED_AT_KEY, now.as_second()).await;
            signed.add(build_cookie(token.to_owned(), &state.config, VALID_DAYS));
        }

        Ok(None) => {
            signed.remove(build_cookie(String::new(), &state.config, 0));
        }

        Err(e) => {
            tracing::error!(e = ?e, "error renewing remember_me token");
        }
    }

    next.run(request).await
}
