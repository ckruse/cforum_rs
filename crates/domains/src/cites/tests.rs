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
use pretty_assertions::assert_eq;
use url::Url;

use super::*;

fn config() -> Config {
    Config {
        base_url: Url::parse("https://forum.example.org/").unwrap(),
        ..cf_fixtures::config()
    }
}

#[test]
fn message_id_from_url_recognizes_message_urls_of_this_forum_only() {
    let config = config();

    assert_eq!(
        message_id_from_url(&config, "https://forum.example.org/html/2024/nov/23/ein-thread/4711#m4711"),
        Some(4711)
    );
    assert_eq!(message_id_from_url(&config, "https://forum.example.org/html/2024/nov/23/ein-thread"), None);
    assert_eq!(message_id_from_url(&config, "https://example.org/html/2024/nov/23/ein-thread/4711"), None);
}
