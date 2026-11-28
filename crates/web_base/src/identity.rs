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

use cf_core::config::Config;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use tower_cookies::Cookies;

use crate::message_input::MessageInput;
use crate::middlewares::context::{ANONYMOUS_COOKIE, Ctx};
use crate::middlewares::remember_me::build_named_cookie;

pub const AUTHOR_COOKIE: &str = "cforum_author";
pub const EMAIL_COOKIE: &str = "cforum_email";
pub const HOMEPAGE_COOKIE: &str = "cforum_homepage";

const VALID_DAYS: i64 = 30;
const COOKIE_VALUE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'@');

pub fn anonymous_uuid(ctx: &Ctx) -> Option<String> {
    if ctx.current_user.is_some() {
        return None;
    }

    Some(
        ctx.anonymous_uuid
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
    )
}

pub fn save(cookies: &Cookies, config: &Config, uuid: &str, input: &MessageInput) {
    let values = [
        (ANONYMOUS_COOKIE, uuid),
        (AUTHOR_COOKIE, input.author.as_str()),
        (EMAIL_COOKIE, input.email.as_str()),
        (HOMEPAGE_COOKIE, input.homepage.as_str()),
    ];

    for (name, value) in values {
        if !value.is_empty() {
            let value = utf8_percent_encode(value, COOKIE_VALUE).to_string();
            cookies.add(build_named_cookie(name, value, config, VALID_DAYS));
        }
    }
}
