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
use url::Url;

use super::*;
use crate::{Config, render};

const MENTIONS: [Mention; 2] = [
    Mention {
        name: "dedlfix",
        user_id: 27,
        classes: ".highlighted-user",
        status: "",
    },
    Mention {
        name: "Rolf B",
        user_id: 3833,
        classes: "",
        status: "",
    },
];

const DEDLFIX: &str = "<a href=\"/users/27\" class=\"mention registered-user highlighted-user\" rel=\"nofollow \
                       noopener noreferrer\">@dedlfix</a>";

fn markup(markdown: &str, mentions: &[Mention]) -> String {
    let config = Config {
        follow_allowlist: None,
        link_target_blank: false,
        base: Url::parse("https://forum.selfhtml.org/").unwrap(),
        html: false,
        header_start_index: 1,
    };

    render(markdown, &config, None, mentions)
}

#[test]
fn links_mentions_with_their_classes() {
    assert_eq!(
        markup("Hallo @dedlfix und @Rolf B.", &MENTIONS),
        format!(
            "<p>Hallo {DEDLFIX} und <a href=\"/users/3833\" class=\"mention registered-user\" rel=\"nofollow noopener \
             noreferrer\">@Rolf B</a>.</p>\n"
        )
    );
}

#[test]
fn needs_a_boundary_before_the_at_sign() {
    assert_eq!(markup("foo@dedlfix", &MENTIONS), "<p>foo@dedlfix</p>\n");
    assert_eq!(
        markup("https://mastodon.social/@dedlfix a@dedlfix.de", &MENTIONS),
        "<p>https://mastodon.social/@dedlfix a@dedlfix.de</p>\n"
    );
    assert_eq!(markup("(@dedlfix)", &MENTIONS), format!("<p>({DEDLFIX})</p>\n"));
}

#[test]
fn needs_the_end_of_the_name() {
    assert_eq!(markup("@dedlfixer", &MENTIONS), "<p>@dedlfixer</p>\n");
}

#[test]
fn skips_double_at_signs_escapes_and_code() {
    assert_eq!(markup("@@dedlfix", &MENTIONS), "<p>@@dedlfix</p>\n");
    assert_eq!(markup("`@dedlfix`", &MENTIONS), "<p><code>@dedlfix</code></p>\n");
    assert_eq!(markup("``@dedlfix``", &MENTIONS), "<p><code>@dedlfix</code></p>\n");
    assert_eq!(markup("\\@dedlfix @dedlfix", &MENTIONS), format!("<p>@dedlfix {DEDLFIX}</p>\n"));
    assert!(!markup("~~~\n@dedlfix\n~~~", &MENTIONS).contains("mention"));
}

#[test]
fn skips_links() {
    assert_eq!(
        markup("[@dedlfix](https://x.de/@dedlfix)", &MENTIONS),
        "<p><a href=\"https://x.de/@dedlfix\" rel=\"nofollow noopener noreferrer\">@dedlfix</a></p>\n"
    );
}

#[test]
fn does_not_hide_mentions_after_an_unterminated_code_block() {
    assert!(markup("`a @dedlfix", &MENTIONS).contains(DEDLFIX));
}

#[test]
fn prefers_the_longest_matching_name() {
    let mentions = [
        Mention {
            name: "Max",
            user_id: 1,
            classes: "",
            status: "",
        },
        Mention {
            name: "Max Mustermann",
            user_id: 2,
            classes: "",
            status: "",
        },
    ];

    let html = markup("@Max Mustermann und @Max", &mentions);

    assert!(html.contains(">@Max Mustermann</a> und <a href=\"/users/1\""));
}

#[test]
fn keeps_markdown_in_names() {
    let mentions = [Mention {
        name: "_a_",
        user_id: 5,
        classes: "",
        status: "",
    }];

    assert!(markup("@_a_ und `@_a_`", &mentions).ends_with(">@_a_</a> und <code>@_a_</code></p>\n"));
}

fn candidate(text: &str, in_quote: bool) -> MentionCandidate {
    MentionCandidate {
        text: text.to_owned(),
        in_quote,
    }
}

#[test]
fn candidates_take_the_rest_of_the_line() {
    assert_eq!(
        mention_candidates("Hallo @Rolf B, wie geht's?\nZweite Zeile"),
        vec![candidate("Rolf B, wie geht's?", false)]
    );
}

#[test]
fn candidates_mark_quoted_lines() {
    assert_eq!(
        mention_candidates("> @dedlfix schrieb\n@Rolf B"),
        vec![candidate("dedlfix schrieb", true), candidate("Rolf B", false)]
    );
}

#[test]
fn candidates_skip_code_links_and_escaped_mentions() {
    assert_eq!(
        mention_candidates(
            "`@code` ``@code`` \\@escaped @@doppelt a@b.de https://x.de/@url\n```\n@fenced\n```\n@frei `x`"
        ),
        vec![candidate("frei", false)]
    );
}

#[test]
fn candidates_need_a_name_after_the_at_sign() {
    assert!(mention_candidates("foo @ bar und mail@").is_empty());
}

#[test]
fn candidates_are_limited_in_number() {
    assert_eq!(50, mention_candidates(&"@a ".repeat(60)).len());
}

#[test]
fn candidates_are_limited_in_length() {
    let candidates = mention_candidates(&format!("@{}", "a".repeat(100)));

    assert_eq!(vec![candidate(&"a".repeat(60), false)], candidates);
}
