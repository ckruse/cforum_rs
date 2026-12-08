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

use super::*;

fn account(handle: &str, url: &str) -> Option<MastodonAccount> {
    Some(MastodonAccount {
        handle: handle.to_owned(),
        url: url.to_owned(),
        host: url
            .trim_start_matches("https://")
            .split('/')
            .next()
            .unwrap_or_default()
            .to_owned(),
    })
}

#[test]
fn parses_handles() {
    let expected = account("@rudi@mastodon.social", "https://mastodon.social/@rudi");

    assert_eq!(expected, parse_mastodon("@rudi@mastodon.social"));
    assert_eq!(expected, parse_mastodon("rudi@mastodon.social"));
    assert_eq!(expected, parse_mastodon("  @rudi@Mastodon.Social "));
}

#[test]
fn parses_profile_urls() {
    let expected = account("@rudi@mastodon.social", "https://mastodon.social/@rudi");

    assert_eq!(expected, parse_mastodon("https://mastodon.social/@rudi"));
    assert_eq!(expected, parse_mastodon("https://mastodon.social/@rudi/"));
    assert_eq!(expected, parse_mastodon("http://mastodon.social/@rudi"));
}

#[test]
fn keeps_dots_and_dashes_in_names() {
    assert_eq!(
        account("@rudi.r_2-x@chaos.social", "https://chaos.social/@rudi.r_2-x"),
        parse_mastodon("@rudi.r_2-x@chaos.social")
    );
}

#[test]
fn rejects_invalid_input() {
    for input in [
        "",
        "rudi",
        "@rudi",
        "@rudi@",
        "@@mastodon.social",
        "@rudi@localhost",
        "@rudi@127.0.0.1",
        "@rudi@a@b.social",
        "@ru di@mastodon.social",
        "@rudi@masto/don.social",
        "@\"><script>@mastodon.social",
        "https://mastodon.social/",
        "https://mastodon.social/rudi",
        "https://mastodon.social/users/rudi",
        "https://mastodon.social/@rudi/123",
        "https://mastodon.social/@rudi?x=1",
        "https://mastodon.social/@rudi#top",
        "https://mastodon.social:8443/@rudi",
        "https://user@mastodon.social/@rudi",
        "ftp://mastodon.social/@rudi",
        "javascript:alert(1)",
    ] {
        assert_eq!(None, parse_mastodon(input), "{input}");
    }
}

#[test]
fn parses_instances() {
    for input in ["mastodon.social", "https://mastodon.social/", "@rudi@mastodon.social"] {
        assert_eq!(Some("mastodon.social".to_owned()), parse_instance(input), "{input}");
    }

    for input in [
        "localhost",
        "https://mastodon.social/@rudi",
        "https://evil.example?x=mastodon.social",
    ] {
        assert_eq!(None, parse_instance(input), "{input}");
    }
}
