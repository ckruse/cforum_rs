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

fn config() -> Config {
    Config {
        follow_allowlist: None,
        link_target_blank: false,
        base: Url::parse("https://forum.selfhtml.org/").unwrap(),
        html: false,
        header_start_index: 1,
    }
}

fn html(markdown: &str) -> String {
    render(markdown, &config(), None, &[])
}

#[test]
fn shifts_headings_by_the_start_index() {
    let config = Config {
        header_start_index: 3,
        ..config()
    };

    assert_eq!(render("###### foo", &config, None, &[]), "<h6>foo</h6>");
}

#[test]
fn renders_html_and_entities_as_text() {
    assert_eq!(html("<p>lala"), "<p>&lt;p&gt;lala</p>\n");
    assert_eq!(html("&amp;lala"), "<p>&amp;amp;lala</p>\n");
    assert_eq!(html("<div>\n*a*\n</div>"), "<p>&lt;div&gt;\n<em>a</em>\n&lt;/div&gt;</p>\n");
    assert_eq!(
        html("[a](http://x.de/ \"t&#0;u\")"),
        "<p><a href=\"http://x.de/\" title=\"t\u{FFFD}u\" rel=\"nofollow noopener noreferrer\">a</a></p>\n"
    );
}

#[test]
fn passes_html_through_for_blog_articles() {
    let config = Config { html: true, ..config() };

    assert_eq!(render("<b>a</b> &amp;", &config, None, &[]), "<p><b>a</b> &amp;</p>\n");
    assert_eq!(render("<a href=\"/~u\">x</a>", &config, None, &[]), "<p><a href=\"/~u\">x</a></p>\n");
}

#[test]
fn does_not_allow_xss() {
    let html = html(
        "> `ruby{foo: '</script><script>alert(/XSS/)</script>'}`\n\n~~~php\n<?php $foo = '</script>'; \
         ?>\n~~~\n\n<script>alert(1)</script>\n\n[a](javascript:alert(1)) ![b](javascript:alert(1))",
    );

    assert!(!html.contains("<script"), "{html}");
    assert!(!html.contains("</script"), "{html}");
    assert!(!html.contains("href=\"javascript"), "{html}");
    assert!(!html.contains("src=\"javascript"), "{html}");
}

#[test]
fn links_only_allowed_schemes() {
    let html = html("[a](tel:123) [b](java\tscript:x) [c](#m1) [d](bild.png) [e](mailto:a@example.org)");

    assert!(!html.contains("href=\"tel"), "{html}");
    assert!(!html.contains("href=\"java"), "{html}");
    assert!(html.contains("href=\"#m1\""), "{html}");
    assert!(html.contains("href=\"bild.png\""), "{html}");
    assert!(html.contains("href=\"mailto:a@example.org\""), "{html}");
}

#[test]
fn marks_up_code_blocks_for_the_highlighter() {
    assert_eq!(
        html("~~~ css\n#foo { color: red; }\n~~~"),
        "<pre class=\"code-block\" tabindex=\"0\" aria-label=\"Codeblock (css)\"><code class=\"block \
         language-css\">#foo { color: red; }\n</code></pre>\n"
    );
    assert_eq!(
        html("~~~\n#include <stdio>\n~~~"),
        "<pre class=\"code-block\" tabindex=\"0\" aria-label=\"Codeblock\"><code class=\"block\">#include \
         &lt;stdio&gt;\n</code></pre>\n"
    );
}

#[test]
fn keeps_the_written_language_name() {
    assert!(html("```c++\nstd::string s;\n```").contains("<code class=\"block language-c++\">"));
    assert!(html("```JS\nlet a;\n```").contains("<code class=\"block language-JS\">"));
    // tilde fences are lowercased before parsing
    assert!(html("~~~JS\nlet a;\n~~~").contains("<code class=\"block language-js\">"));
}

#[test]
fn renders_inline_code_with_language() {
    assert_eq!(
        html("`<h1>Mascha &amp; der Bär</h1>`{:.language-html}"),
        "<p><code class=\"language-html\">&lt;h1&gt;Mascha &amp;amp; der Bär&lt;/h1&gt;</code></p>\n"
    );
    assert_eq!(html("`<b>`"), "<p><code>&lt;b&gt;</code></p>\n");
}

#[test]
fn renders_links_with_target_and_rel() {
    let config = Config {
        link_target_blank: true,
        follow_allowlist: allowlist(&["bar".to_owned()]),
        ..config()
    };

    assert_eq!(
        render("[foo](https://bar/) [baz](https://baz/)", &config, None, &[]),
        "<p><a href=\"https://bar/\" target=\"_blank\" rel=\"noopener noreferrer\">foo<span \
         class=\"visually-hidden\"> (öffnet in neuem Tab)</span></a> <a href=\"https://baz/\" target=\"_blank\" \
         rel=\"nofollow noopener noreferrer\">baz<span class=\"visually-hidden\"> (öffnet in neuem \
         Tab)</span></a></p>\n"
    );
    assert!(html("[foo](https://bar/)").contains("rel=\"nofollow noopener noreferrer\""));
}

#[test]
fn checks_relative_links_against_the_base() {
    let config = Config {
        follow_allowlist: allowlist(&["forum\\.selfhtml\\.org".to_owned()]),
        ..config()
    };

    assert!(render("[a](/users/1)", &config, None, &[]).contains("rel=\"noopener noreferrer\""));
}

#[test]
fn skips_invalid_allowlist_entries() {
    let allowlist = allowlist(&["(".to_owned(), "bar".to_owned(), String::new()]).unwrap();

    assert_eq!(allowlist.as_str(), "^(?:bar)$");
}

#[test]
fn renders_newlines() {
    assert_eq!(html("abc\\\\\nfoo  \nbar\nbaz"), "<p>abc<br>\nfoo<br>\nbar\nbaz</p>\n");
}

#[test]
fn renders_footnotes_with_document_id() {
    assert_eq!(
        render("a[^1]\n\n[^1]: b", &config(), Some("m1"), &[]),
        concat!(
            "<p>a<sup class=\"footnote-ref\"><a href=\"#fn-m1-1\" id=\"fnref-m1-1\" aria-label=\"Fußnote 1\">[1]</a>",
            "</sup></p>\n<hr class=\"footnotes-sep\">\n<section class=\"footnotes\">\n<ol class=\"footnotes-list\">\n",
            "<li id=\"fn-m1-1\" class=\"footnote-item\"><p>b ",
            "<a href=\"#fnref-m1-1\" class=\"footnote-backref\" aria-label=\"Zurück zum Text\">↩︎</a></p>\n",
            "</li>\n</ol>\n</section>\n",
        )
    );
}

#[test]
fn labels_repeated_footnote_references() {
    let html = html("a[^1] b[^1]\n\n[^1]: c");

    assert!(html.contains("id=\"fnref1:1\" aria-label=\"Fußnote 1\">[1:1]</a>"), "{html}");
}

#[test]
fn wraps_tables_in_a_scrollable_region() {
    assert_eq!(
        html("| a |\n|---|\n| b |"),
        concat!(
            "<div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Tabelle\"><table>\n",
            "<thead>\n<tr>\n<th>a</th>\n</tr>\n</thead>\n",
            "<tbody>\n<tr>\n<td>b</td>\n</tr>\n</tbody>\n",
            "</table>\n</div>\n",
        )
    );
}

#[test]
fn renders_tight_and_loose_lists() {
    assert_eq!(html("- a\n- b\n  - c"), "<ul>\n<li>a</li>\n<li>b\n<ul>\n<li>c</li>\n</ul>\n</li>\n</ul>\n");
}

#[test]
fn needs_two_tildes_for_strikethrough() {
    assert_eq!(html("~~a~~ ~b~"), "<p><s>a</s> ~b~</p>\n");
}

#[test]
fn applies_ials() {
    assert_eq!(html("*abcd *def**{:.good}"), "<p><em class=\"good\">abcd <em>def</em></em></p>\n");
    assert_eq!(html("*abcd *def*{:.good}*"), "<p><em>abcd <em class=\"good\">def</em></em></p>\n");
    assert_eq!(html("_abcd_{:.bad @de}"), "<p><em class=\"bad\" lang=\"de\">abcd</em></p>\n");
    assert_eq!(html("_abcd_{: .mention #fn1 .good}"), "<p><em class=\"good\">abcd</em></p>\n");
    assert_eq!(
        html("`&copy`{:.language-html} - `&copy;`{:.language-html}"),
        "<p><code class=\"language-html\">&amp;copy</code> - <code class=\"language-html\">&amp;copy;</code></p>\n"
    );
}

#[test]
fn applies_block_ials() {
    assert_eq!(html("# abcd\n{:.good @de}"), "<h1 class=\"good\" lang=\"de\">abcd</h1>");
    assert_eq!(html("a\n\n{:.good}"), "<p class=\"good\">a</p>\n");
}

#[test]
fn ignores_everything_but_class_and_lang() {
    assert_eq!(html("*foo*{: style=\"color:limegreen;\"}"), "<p><em>foo</em></p>\n");
    assert_eq!(html("*foo*{: onclick=\"alert\"}"), "<p><em>foo</em></p>\n");
}

#[test]
fn ignores_escaped_ials() {
    assert_eq!(html("*foo*\\{:.good}"), "<p><em>foo</em>{:.good}</p>\n");
}

#[test]
fn renders_the_signature() {
    assert_eq!(
        html("a\n-- \n*foo*  \n- bar"),
        "<p>a</p>\n<div class=\"signature\">-- <br>\n<em>foo</em><br>\n- bar\n</div>\n"
    );
    assert_eq!(html("-- \nfoo bar\n\n-- \nfoo"), "<p>--\nfoo bar</p>\n<div class=\"signature\">-- <br>\nfoo\n</div>\n");
}

#[test]
fn renders_signature_blocks_as_text() {
    assert_eq!(html("a\n\n-- \nfoo\n```\nbar\n```"), "<p>a</p>\n<div class=\"signature\">-- <br>\nfoo\nbar\n</div>\n");
    assert!(!html("a\n\n-- \nfoo^[bar]").contains("fnref"));
}

#[test]
fn marks_up_formulas_for_the_browser() {
    assert_eq!(html("Sei $$x<y$$ gegeben."), "<p>Sei <code class=\"math-source\">$$x&lt;y$$</code> gegeben.</p>\n");
    assert_eq!(html("$$a_1 * b_2 * c$$"), "<p><code class=\"math-source math-display\">$$a_1 * b_2 * c$$</code></p>\n");
    assert_eq!(html("$$\na\n$$"), "<p><code class=\"math-source math-display\">$$\na\n$$</code></p>\n");
    assert_eq!(html("`$$x$$`"), "<p><code>$$x$$</code></p>\n");
    assert_eq!(html("nur $$ eins"), "<p>nur $$ eins</p>\n");
    assert_eq!(html("kostet $5 oder $6"), "<p>kostet $5 oder $6</p>\n");
}

#[test]
fn renders_mentions_with_status() {
    let mentions = [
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

    assert_eq!(
        render("Hallo @dedlfix und @Rolf B!", &config(), None, &mentions),
        concat!(
            "<p>Hallo <a href=\"/users/27\" class=\"mention registered-user highlighted-user\" ",
            "rel=\"nofollow noopener noreferrer\">@dedlfix",
            "<span class=\"visually-hidden\"> (hervorgehobener Autor)</span></a> und ",
            "<a href=\"/users/3833\" class=\"mention registered-user\" rel=\"nofollow noopener noreferrer\">",
            "@Rolf B</a>!</p>\n",
        )
    );
}

#[test]
fn adds_no_status_to_other_links() {
    let mentions = [Mention {
        name: "dedlfix",
        user_id: 27,
        classes: "",
        status: "hervorgehobener Autor",
    }];

    assert!(!render("[x](/users/27)", &config(), None, &mentions).contains("visually-hidden"));
}

#[test]
fn renders_mentions_with_markdown_in_the_name() {
    let mentions = [Mention {
        name: "*a_b]{c",
        user_id: 5,
        classes: "",
        status: "",
    }];

    assert_eq!(
        render("Hallo @*a_b]{c!", &config(), None, &mentions),
        "<p>Hallo <a href=\"/users/5\" class=\"mention registered-user\" rel=\"nofollow noopener \
         noreferrer\">@*a_b]{c</a>!</p>\n"
    );
}

#[test]
fn anchors_the_allowlist_at_the_end() {
    let config = Config {
        follow_allowlist: allowlist(&["forum\\.selfhtml\\.org".to_owned()]),
        ..config()
    };

    assert!(render("[a](https://forum.selfhtml.org.evil.com/)", &config, None, &[]).contains("rel=\"nofollow "));
    assert!(render("[a](https://forum.selfhtml.org/)", &config, None, &[]).contains("rel=\"noopener noreferrer\""));
}

#[test]
fn adds_nofollow_to_unparsable_links() {
    let config = Config {
        follow_allowlist: allowlist(&["forum\\.selfhtml\\.org".to_owned()]),
        ..config()
    };

    assert!(render("[a](http://[::1)", &config, None, &[]).contains("rel=\"nofollow "));
}

#[test]
fn survives_deeply_nested_markdown() {
    let quotes = ">".repeat(10_000) + " x";
    let emphasis = "*".repeat(10_000) + "x" + &"*".repeat(10_000);

    assert!(render(&quotes, &config(), None, &[]).contains('x'));
    assert!(render(&emphasis, &config(), None, &[]).contains('x'));
}

#[test]
fn many_inline_ials_and_angle_brackets_are_linear() {
    let ials = "*a*{:.good}".repeat(20_000);
    let escaped_ials = r"\*{:.good}".repeat(20_000);
    let brackets = "<a".repeat(50_000);

    assert!(render(&ials, &config(), None, &[]).contains("<em class=\"good\">a</em>"));
    assert!(render(&escaped_ials, &config(), None, &[]).contains('*'));
    assert!(render(&brackets, &config(), None, &[]).contains("&lt;a"));
}
