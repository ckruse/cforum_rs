use pretty_assertions::assert_eq;

use super::*;

fn config() -> Config {
    Config {
        follow_whitelist: None,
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

    assert_eq!(render("# foo", &config, None, &[]), "<h3>foo</h3>");
    assert_eq!(render("## foo", &config, None, &[]), "<h4>foo</h4>");
    assert_eq!(render("###### foo", &config, None, &[]), "<h6>foo</h6>");
}

#[test]
fn renders_html_and_entities_as_text() {
    assert_eq!(html("<p>lala"), "<p>&lt;p&gt;lala</p>\n");
    assert_eq!(html("&amp;lala"), "<p>&amp;amp;lala</p>\n");
    assert_eq!(html("<div>\n*a*\n</div>"), "<p>&lt;div&gt;\n<em>a</em>\n&lt;/div&gt;</p>\n");
}

#[test]
fn keeps_autolinks() {
    assert_eq!(
        html("<https://wwwtech.de/>"),
        "<p><a href=\"https://wwwtech.de/\" rel=\"nofollow noopener noreferrer\">https://wwwtech.de/</a></p>\n"
    );
}

#[test]
fn passes_html_through_for_blog_articles() {
    let config = Config { html: true, ..config() };

    assert_eq!(render("<b>a</b> &amp;", &config, None, &[]), "<p><b>a</b> &amp;</p>\n");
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
fn marks_good_and_bad_examples() {
    assert!(html("~~~html, bad\n<b>\n~~~").contains("<code class=\"block bad language-html\">"));
    assert!(html("~~~js,good\nx\n~~~").contains("<code class=\"block good language-js\">"));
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
        follow_whitelist: whitelist(&["bar".to_owned()]),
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
        follow_whitelist: whitelist(&["forum\\.selfhtml\\.org".to_owned()]),
        ..config()
    };

    assert!(render("[a](/users/1)", &config, None, &[]).contains("rel=\"noopener noreferrer\""));
}

#[test]
fn skips_invalid_whitelist_entries() {
    let whitelist = whitelist(&["(".to_owned(), "bar".to_owned(), String::new()]).unwrap();

    assert_eq!(whitelist.as_str(), "^(?:bar)$");
}

#[test]
fn encodes_link_destinations() {
    assert_eq!(
        html("[a](https://de.wikipedia.org/wiki/Ä_b?x=1&y=2)"),
        "<p><a href=\"https://de.wikipedia.org/wiki/%C3%84_b?x=1&amp;y=2\" rel=\"nofollow noopener \
         noreferrer\">a</a></p>\n"
    );
}

#[test]
fn loads_images_lazily() {
    assert_eq!(html("![a](b.png)"), "<p><img src=\"b.png\" alt=\"a\" loading=\"lazy\"></p>\n");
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
    assert_eq!(html("1. a\n\n2. b"), "<ol>\n<li>\n<p>a</p>\n</li>\n<li>\n<p>b</p>\n</li>\n</ol>\n");
    assert_eq!(html("3. a"), "<ol start=\"3\">\n<li>a</li>\n</ol>\n");
}

#[test]
fn needs_two_tildes_for_strikethrough() {
    assert_eq!(html("~~a~~ ~b~"), "<p><s>a</s> ~b~</p>\n");
}

#[test]
fn applies_ials() {
    assert_eq!(html("*abcd*{:.foo}"), "<p><em class=\"foo\">abcd</em></p>\n");
    assert_eq!(html("*abcd *def**{:.foo}"), "<p><em class=\"foo\">abcd <em>def</em></em></p>\n");
    assert_eq!(html("*abcd *def*{:.foo}*"), "<p><em>abcd <em class=\"foo\">def</em></em></p>\n");
    assert_eq!(html("*abcd*{:.foo.bar}"), "<p><em class=\"foo bar\">abcd</em></p>\n");
    assert_eq!(html("_abcd_{:.bar #foo @de}"), "<p><em class=\"bar\" id=\"foo\" lang=\"de\">abcd</em></p>\n");
    assert_eq!(
        html("_abcd_{:#foo} **foo**{:.bar}"),
        "<p><em id=\"foo\">abcd</em> <strong class=\"bar\">foo</strong></p>\n"
    );
    assert_eq!(
        html("`&copy`{:.language-html} - `&copy;`{:.language-html}"),
        "<p><code class=\"language-html\">&amp;copy</code> - <code class=\"language-html\">&amp;copy;</code></p>\n"
    );
}

#[test]
fn applies_block_ials() {
    assert_eq!(html("# abcd\n{:.foo #lulu}"), "<h1 class=\"foo\" id=\"lulu\">abcd</h1>");
    assert_eq!(html("a\n\n{:.foo}"), "<p class=\"foo\">a</p>\n");
}

#[test]
fn ignores_everything_but_id_class_and_lang() {
    assert_eq!(html("*foo*{: style=\"color:limegreen;\"}"), "<p><em>foo</em></p>\n");
    assert_eq!(html("*foo*{: onclick=\"alert\"}"), "<p><em>foo</em></p>\n");
}

#[test]
fn ignores_escaped_ials() {
    assert_eq!(html("*foo*\\{:.bar}"), "<p><em>foo</em>{:.bar}</p>\n");
}

#[test]
fn renders_the_signature() {
    assert_eq!(html("a\n-- \nfoo"), "<p>a</p>\n<div class=\"signature\">-- <br>\nfoo\n</div>\n");
    assert_eq!(
        html("a\n-- \n*foo*  \n- bar"),
        "<p>a</p>\n<div class=\"signature\">-- <br>\n<em>foo</em><br>\n- bar\n</div>\n"
    );
    assert_eq!(html("-- \nfoo bar\n\n-- \nfoo"), "<p>--\nfoo bar</p>\n<div class=\"signature\">-- <br>\nfoo\n</div>\n");
}

#[test]
fn puts_footnotes_after_the_signature() {
    let html = html("a[^1]\n\n[^1]: b\n-- \nsig");

    assert!(html.find("class=\"signature\"") < html.find("class=\"footnotes\""), "{html}");
}

#[test]
fn marks_up_formulas_for_the_browser() {
    assert_eq!(html("Sei $$x<y$$ gegeben."), "<p>Sei <code class=\"math-source\">$$x&lt;y$$</code> gegeben.</p>\n");
    assert_eq!(html("$$a_1 * b_2 * c$$"), "<p><code class=\"math-source\">$$a_1 * b_2 * c$$</code></p>\n");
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
fn anchors_the_whitelist_at_the_end() {
    let config = Config {
        follow_whitelist: whitelist(&["forum\\.selfhtml\\.org".to_owned()]),
        ..config()
    };

    assert!(render("[a](https://forum.selfhtml.org.evil.com/)", &config, None, &[]).contains("rel=\"nofollow "));
    assert!(render("[a](https://forum.selfhtml.org/)", &config, None, &[]).contains("rel=\"noopener noreferrer\""));
}

#[test]
fn adds_nofollow_to_unparsable_links() {
    let config = Config {
        follow_whitelist: whitelist(&["forum\\.selfhtml\\.org".to_owned()]),
        ..config()
    };

    assert!(render("[a](http://[::1)", &config, None, &[]).contains("rel=\"nofollow "));
}
