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

use pretty_assertions::assert_eq;
use tower_cookies::cookie::time::Duration;

use super::*;

#[test]
fn build_cookie_is_locked_down() {
    let insecure = cf_fixtures::config();
    let secure = Config {
        secure_cookies: true,
        cookie_domain: Some("example.org".to_owned()),
        ..cf_fixtures::config()
    };

    let cases = [(&insecure, false, None), (&secure, true, Some("example.org"))];

    for (config, is_secure, domain) in cases {
        let cookie = build_cookie("token".to_owned(), config, 3);

        assert_eq!("remember_me", cookie.name());
        assert_eq!("token", cookie.value());
        assert_eq!(Some("/"), cookie.path());
        assert_eq!(Some(true), cookie.http_only());
        assert_eq!(Some(SameSite::Lax), cookie.same_site());
        assert_eq!(Some(is_secure), cookie.secure());
        assert_eq!(domain, cookie.domain());

        let expires_in = cookie.expires_datetime().unwrap() - OffsetDateTime::now_utc();
        assert!((expires_in - Duration::days(3)).abs() < Duration::seconds(5), "{expires_in}");
    }
}
