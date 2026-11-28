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

use super::*;

const MENTIONS: [Mention; 2] = [
    Mention {
        name: "dedlfix",
        user_id: 27,
        classes: ".highlighted-user",
        status: "hervorgehobener Autor",
    },
    Mention {
        name: "Rolf B",
        user_id: 3833,
        classes: "",
        status: "",
    },
];

#[test]
fn links_mentions_with_their_classes() {
    assert_eq!(
        markup("Hallo @dedlfix und @Rolf B.", &MENTIONS),
        "Hallo [@dedlfix](/users/27){: .mention .registered-user .highlighted-user} und [@Rolf B](/users/3833){: \
         .mention .registered-user }."
    );
}

#[test]
fn matches_mid_word_like_cforum() {
    assert!(markup("foo@dedlfix", &MENTIONS).contains("[@dedlfix]"));
}

#[test]
fn needs_the_end_of_the_name() {
    assert_eq!(markup("@dedlfixer", &MENTIONS), "@dedlfixer");
}

#[test]
fn skips_double_at_signs_and_code() {
    assert_eq!(markup("@@dedlfix", &MENTIONS), "@@dedlfix");
    assert_eq!(markup("`@dedlfix`", &MENTIONS), "`@dedlfix`");
    assert_eq!(markup("~~~\n@dedlfix\n~~~", &MENTIONS), "~~~\n@dedlfix\n~~~");
}

#[test]
fn does_not_hide_mentions_after_an_unterminated_code_block() {
    assert!(markup("~~~\n@dedlfix", &MENTIONS).contains("[@dedlfix]"));
    assert!(markup("`a @dedlfix", &MENTIONS).contains("[@dedlfix]"));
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

    assert_eq!(
        markup("@Max Mustermann und @Max", &mentions),
        "[@Max Mustermann](/users/2){: .mention .registered-user } und [@Max](/users/1){: .mention .registered-user }"
    );
}

#[test]
fn skips_backtick_code_blocks() {
    assert!(
        markup("```js\n@dedlfix\n```\n@dedlfix", &MENTIONS)
            .ends_with("\n[@dedlfix](/users/27){: .mention .registered-user .highlighted-user}")
    );
}

#[test]
fn closes_code_blocks_only_with_a_matching_fence() {
    assert_eq!(markup("````\n```\n@dedlfix\n````", &MENTIONS), "````\n```\n@dedlfix\n````");
    assert_eq!(markup("~~~\n```\n@dedlfix\n~~~", &MENTIONS), "~~~\n```\n@dedlfix\n~~~");
}

#[test]
fn escapes_markdown_in_names() {
    let mentions = [Mention {
        name: "*a_b]{c",
        user_id: 5,
        classes: "",
        status: "",
    }];

    assert_eq!(markup("@*a_b]{c", &mentions), "[@\\*a\\_b\\]\\{c](/users/5){: .mention .registered-user }");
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
fn candidates_skip_code_and_escaped_mentions() {
    assert_eq!(
        mention_candidates("`@code` und \\@escaped und @@doppelt\n```\n@fenced\n```\n@frei `x`"),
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
