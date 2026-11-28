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

use super::Token::*;
use super::{Token, lines};

fn tokens(input: &str) -> Vec<Token<'_>> {
    super::tokens(input, &|name, param| {
        if name == "link" && param != "x" {
            Some(super::Link::new("", param))
        } else {
            None
        }
    })
}

#[test]
fn splits_text_breaks_quotes_and_signatures() {
    assert_eq!(
        tokens("a<br />\u{7f}b<br/>-- <br />sig"),
        vec![Text("a"), Break, Quote, Text("b"), Signature, Text("sig")]
    );
}

#[test]
fn directive_parameters_end_at_the_first_unescaped_bracket() {
    assert_eq!(tokens(r"[link:a\]b]c]"), vec![Link(super::Link::new("", r"a\]b")), Text("c]")]);
}

#[test]
fn directives_without_end_or_across_line_breaks_are_text() {
    assert_eq!(tokens("[link:a"), vec![Text("["), Text("link:a")]);
    assert_eq!(tokens("[link:a<br />b]"), vec![Text("["), Text("link:a"), Break, Text("b]")]);
}

#[test]
fn code_runs_until_the_first_end_tag() {
    assert_eq!(
        tokens("[code lang=js]a<br />[link:b][/code][/code]"),
        vec![
            Code {
                lang: Some("js".to_owned()),
                body: "a<br />[link:b]",
                source: "[code lang=js]a<br />[link:b][/code]"
            },
            Text("["),
            Text("/code]")
        ]
    );
    assert_eq!(tokens("[code]a"), vec![Text("["), Text("code]a")]);
    assert_eq!(tokens("[codex]a[/code]")[0], Text("["));
}

#[test]
fn nested_code_is_balanced() {
    assert_eq!(
        tokens("[code]a[code]b[/code]"),
        vec![
            Text("["),
            Text("code]a"),
            Code {
                lang: None,
                body: "b",
                source: "[code]b[/code]"
            }
        ]
    );
}

#[test]
fn splits_code_into_lines() {
    assert_eq!(lines("a<br />b<br/><br />"), vec!["a", "b", "", ""]);
    assert_eq!(lines("a"), vec!["a"]);
}
