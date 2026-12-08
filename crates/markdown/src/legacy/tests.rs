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

use super::to_markdown;
use crate::{Config, render};

fn base() -> Url {
    Url::parse("https://forum.selfhtml.org/").unwrap()
}

fn md(content: &str) -> String {
    to_markdown(content, &base())
}

fn html(content: &str) -> String {
    let config = Config {
        follow_allowlist: None,
        link_target_blank: false,
        base: base(),
        html: false,
        header_start_index: 1,
    };

    render(&md(content), &config, None, &[])
}

#[test]
fn line_breaks_and_paragraphs() {
    assert_eq!(md("a<br />b<br/>c"), "a  \nb  \nc");
    assert_eq!(html("a<br />b<br /><br />c"), "<p>a<br>\nb</p>\n<p>c</p>\n");
}

#[test]
fn markdown_syntax_in_text_stays_text() {
    assert_eq!(html("$a$ und $b$"), "<p>$a$ und $b$</p>\n");
    assert_eq!(html("`x` *y* _z_ ~~s~~"), "<p>`x` *y* _z_ ~~s~~</p>\n");
    assert_eq!(html(r"C:\temp\*.txt"), "<p>C:\\temp\\*.txt</p>\n");
    assert_eq!(html("&gt; kein Zitat"), "<p>&gt; kein Zitat</p>\n");
    assert_eq!(html("# h<br />- l<br />+ l<br />1. o<br />2) o"), "<p># h<br>\n- l<br>\n+ l<br>\n1. o<br>\n2) o</p>\n");
    assert_eq!(html("a<br />===<br />b<br />---"), "<p>a<br>\n===<br>\nb<br>\n---</p>\n");
    assert_eq!(html("[x](http://a.de/) [^1] {:.c}"), "<p>[x](http://a.de/) [^1] {:.c}</p>\n");
    assert_eq!(html("a | b<br />--|--"), "<p>a | b<br>\n--|--</p>\n");
}

#[test]
fn leading_spaces_do_not_indent_code() {
    assert_eq!(html("a<br /><br />        b"), "<p>a</p>\n<p>b</p>\n");
}

#[test]
fn entities_are_decoded_once() {
    assert_eq!(html("&lt;b&gt; &amp;lt; &auml;"), "<p>&lt;b&gt; &amp;lt; ä</p>\n");
}

#[test]
fn quotes() {
    assert_eq!(md("\u{7f}a<br />\u{7f}\u{7f} b<br />c"), "> a  \n> > b  \nc");
    assert_eq!(html("\u{7f}zitat<br />antwort"), "<blockquote>\n<p>zitat</p>\n</blockquote>\n<p>antwort</p>\n");
    assert_eq!(md("a \u{7f}b"), "a \\>b");
}

#[test]
fn signature() {
    assert_eq!(md("Text<br />-- <br />Sig"), "Text\n-- \nSig");
    assert_eq!(html("Text<br />-- <br />Sig"), "<p>Text</p>\n<div class=\"signature\">-- <br>\nSig\n</div>\n");
}

#[test]
fn links() {
    assert_eq!(md("[link:http://a.de/]"), r"[http\:\/\/a\.de\/](http://a.de/)");
    assert_eq!(
        html("[link:http://a.de/]"),
        "<p><a href=\"http://a.de/\" rel=\"nofollow noopener noreferrer\">http://a.de/</a></p>\n"
    );
    assert_eq!(
        html("[link: http://a.de/x y@title=*A* [b]"),
        "<p><a href=\"http://a.de/x%20y\" rel=\"nofollow noopener noreferrer\">*A* [b</a></p>\n"
    );
    assert_eq!(
        html(r"[link:http://a.de/x\]y@title=t\]]"),
        "<p><a href=\"http://a.de/x%5Dy\" rel=\"nofollow noopener noreferrer\">t]</a></p>\n"
    );
    assert_eq!(
        html("[link:http://a.de/?a=1&amp;b=(2)]"),
        "<p><a href=\"http://a.de/?a=1&amp;b=(2)\" rel=\"nofollow noopener noreferrer\">http://a.de/?a=1&amp;b=(2)</a></p>\n"
    );
}

#[test]
fn relative_links() {
    assert_eq!(
        html("[link:/faq/#q] [link:../x] [link:?t=1]"),
        "<p><a href=\"/faq/#q\" rel=\"nofollow noopener noreferrer\">/faq/#q</a> <a href=\"../x\" rel=\"nofollow \
         noopener noreferrer\">../x</a> <a href=\"?t=1\" rel=\"nofollow noopener noreferrer\">?t=1</a></p>\n"
    );
}

#[test]
fn old_archive_links_point_to_the_archive_redirect() {
    let expected = format!("{}archiv/1999_3/t05200.htm#a1", base());

    for link in [
        "../../sfarchiv/1999_3/t05200.htm#a1",
        "/selfhtml/sfarchiv/1999_3/t05200.htm#a1",
        "http://www.teamone.de/selfhtml/sfarchiv/1999_3/t05200.htm#a1",
    ] {
        assert_eq!(
            html(&format!("[link:{link}@title=x]")),
            format!("<p><a href=\"{expected}\" rel=\"nofollow noopener noreferrer\">x</a></p>\n"),
            "{link}"
        );
    }
}

#[test]
fn invalid_directives_stay_text() {
    assert_eq!(html("[link:www.a.de/x_y]"), "<p>[link:www.a.de/x_y]</p>\n");
    assert_eq!(html("[link:]"), "<p>[link:]</p>\n");
    assert_eq!(html("[link: ]"), "<p>[link: ]</p>\n");
    assert_eq!(html("[link:http://a.de/@title= ]"), "<p>[link:http://a.de/@title= ]</p>\n");
    assert_eq!(html("[ref:bug;1291@title=BUG]"), "<p>[ref:bug;1291@title=BUG]</p>\n");
    assert_eq!(html("[pref:t=1;m=x]"), "<p>[pref:t=1;m=x]</p>\n");
    assert_eq!(html("[foo:bar]"), "<p>[foo:bar]</p>\n");
    assert_eq!(html("[b]x[/b]"), "<p>[b]x[/b]</p>\n");
}

#[test]
fn declined_directives_are_parsed_again_after_the_bracket() {
    assert_eq!(
        html("[link:x [link:http://a.de/]"),
        "<p>[link:x <a href=\"http://a.de/\" rel=\"nofollow noopener noreferrer\">http://a.de/</a></p>\n"
    );
}

#[test]
fn images() {
    assert_eq!(html("[image:http://a.de/b.png]"), "<p><img src=\"http://a.de/b.png\" alt=\"\" loading=\"lazy\"></p>\n");
    assert_eq!(
        html("[image:http://a.de/b.png@alt=Ein [Bild]"),
        "<p><img src=\"http://a.de/b.png\" alt=\"Ein [Bild\" loading=\"lazy\"></p>\n"
    );
}

#[test]
fn prefs() {
    assert_eq!(
        md("[pref:t=007;m=12]"),
        r"[https\:\/\/forum\.selfhtml\.org\/\?t\=7\&m\=12](https://forum.selfhtml.org/?t=7&m=12)"
    );
    assert_eq!(
        html("[pref:t=1;m=2@title=T]"),
        "<p><a href=\"https://forum.selfhtml.org/?t=1&amp;m=2\" rel=\"nofollow noopener noreferrer\">T</a></p>\n"
    );
    assert_eq!(
        html("[pref:t=85581&amp;m=504111]"),
        "<p><a href=\"https://forum.selfhtml.org/?t=85581&amp;m=504111\" rel=\"nofollow noopener noreferrer\">https://forum.selfhtml.org/?t=85581&amp;m=504111</a></p>\n"
    );
}

#[test]
fn references() {
    assert_eq!(
        html("[ref:self812;html/x.htm]"),
        "<p><a href=\"http://de.selfhtml.org/html/x.htm\" rel=\"nofollow noopener noreferrer\">http://de.selfhtml.org/html/x.htm</a></p>\n"
    );
    assert_eq!(
        html("[ref:self7;y@title=Doku 7]"),
        "<p><a href=\"http://aktuell.de.selfhtml.org/archiv/doku/7.0/y\" rel=\"nofollow noopener noreferrer\">Doku \
         7</a></p>\n"
    );
    assert_eq!(
        html("[ref:zitat;12]"),
        "<p><a href=\"/cites/old/12\" rel=\"nofollow noopener noreferrer\">/cites/old/12</a></p>\n"
    );
}

#[test]
fn iframes_become_links() {
    assert_eq!(
        html("[iframe:http://a.de/]"),
        "<p><a href=\"http://a.de/\" rel=\"nofollow noopener noreferrer\">http://a.de/</a></p>\n"
    );
}

#[test]
fn inline_code() {
    assert_eq!(md("[code]a*b[/code]"), "`a*b`");
    assert_eq!(md("[code lang=JS]x_y[/code]"), "`x_y`{:.language-js}");
    assert_eq!(md("[code lang=]x[/code]"), "`x`");
    assert_eq!(html("[code lang=c++]x[/code]"), "<p><code class=\"language-cpp\">x</code></p>\n");
    assert_eq!(md("[code foo=bar]x[/code]"), "`x`");
    assert_eq!(md("[code]a`b[/code]"), "``a`b``");
    assert_eq!(md("[code]`a[/code]"), "`` `a ``");
    assert_eq!(html("[code]&lt;b&gt; $x$[/code]"), "<p><code>&lt;b&gt; $x$</code></p>\n");
}

#[test]
fn invalid_code_stays_text() {
    assert_eq!(html("[code foo]x[/code]"), "<p>[code foo]x[/code]</p>\n");
    assert_eq!(html("[code][/code]"), "<p>[code][/code]</p>\n");
    assert_eq!(html("[code]offen"), "<p>[code]offen</p>\n");
}

#[test]
fn code_blocks() {
    assert_eq!(
        md("Text [code lang=php]<br />&lt;?php<br />&nbsp;&nbsp;echo 1;<br />[/code] weiter"),
        "Text \n~~~php\n<?php\n  echo 1;\n~~~\nweiter"
    );
    assert_eq!(md("[code]a<br />b[/code]<br />c"), "~~~\na\nb\n~~~\nc");
    assert_eq!(md("[code]a<br />~~~[/code]"), "~~~~\na\n~~~\n~~~~\n");
    assert!(html("Text [code lang=php]a<br />b[/code] weiter").starts_with("<p>Text</p>\n<pre"));
}

#[test]
fn code_blocks_in_quotes() {
    assert_eq!(
        md("\u{7f}[code lang=js]a<br />\u{7f}  b[/code]<br />\u{7f}c<br />d"),
        "> ~~~js\n> a\n>   b\n> ~~~\n> c  \nd"
    );
    assert_eq!(md("\u{7f}x [code]a<br />\u{7f}b[/code] y"), "> x \n> ~~~\n> a\n> b\n> ~~~\n> y");
}

#[test]
fn only_the_first_signature_marker_starts_the_signature() {
    assert_eq!(md("a<br />-- <br />b<br />-- <br />c"), "a\n-- \nb  \n\\-\\-   \nc");
    assert!(!html("a<br />-- <br />b<br />-- <br />c").contains("<h"));
}

#[test]
fn nested_code_is_balanced() {
    assert_eq!(
        md("[code lang=html]&lt;p style=&quot;[code lang=css]color: red[/code]&quot;&gt;[/code] x"),
        "`<p style=\"color: red\">`{:.language-html} x"
    );
    assert_eq!(md("[code]a[code]b[/code]"), "\\[code\\]a`b`");
}

#[test]
fn code_with_a_single_argument_has_no_language() {
    assert_eq!(md("[code=php]$a[/code]"), "`$a`");
}

#[test]
fn links_in_code_blocks_are_listed_below_the_block() {
    let content = r#"[code lang=js]var e = [ref:self812;x.htm@title=getElementById]("x");<br />[link:http://a.de/][/code] weiter"#;

    assert_eq!(
        md(content),
        "~~~js\nvar e = getElementById(\"x\");\nhttp://a.de/\n~~~\n\n\
         - [getElementById](http://de.selfhtml.org/x.htm)\n- [http\\:\\/\\/a\\.de\\/](http://a.de/)\n\n\
         {:.code-links}\n\nweiter"
    );

    let html = html(content);
    assert!(html.contains(
        "<code class=\"block language-js\">var e = getElementById(&quot;x&quot;);\nhttp://a.de/\n</code></pre>"
    ));
    assert!(html.contains(
        "<ul class=\"code-links\">\n<li><a href=\"http://de.selfhtml.org/x.htm\" rel=\"nofollow noopener noreferrer\">getElementById</a></li>\n\
         <li><a href=\"http://a.de/\" rel=\"nofollow noopener noreferrer\">http://a.de/</a></li>\n</ul>\n<p>weiter</p>\n"
    ));
    assert!(!html.contains("{:"));
}

#[test]
fn links_in_quoted_code_blocks_stay_in_the_quote() {
    let html = html("\u{7f}[code]a [link:http://a.de/]<br />\u{7f}b[/code]<br />\u{7f}c<br />d");

    assert!(html.contains("<ul class=\"code-links\">"));
    assert!(html.starts_with("<blockquote>\n<pre"));
    assert!(html.ends_with("<p>c</p>\n</blockquote>\n<p>d</p>\n"));
}

#[test]
fn links_in_code_are_listed_once() {
    assert_eq!(
        md("[code][link:http://a.de/]<br />[link:http://a.de/][/code]")
            .matches("- [")
            .count(),
        1
    );
}

#[test]
fn invalid_directives_in_code_stay_source() {
    assert_eq!(md("[code]a [link:www.x.de]<br />b[/code]"), "~~~\na [link:www.x.de]\nb\n~~~\n");
}

#[test]
fn images_in_code_become_links() {
    assert_eq!(
        md("[code][image:http://a.de/b.png@alt=Bild] [image:http://a.de/c.png]<br />x[/code]"),
        "~~~\nBild http://a.de/c.png\nx\n~~~\n\n\
         - [Bild](http://a.de/b.png)\n- [http\\:\\/\\/a\\.de\\/c\\.png](http://a.de/c.png)\n\n{:.code-links}\n\n"
    );
}

#[test]
fn links_in_inline_code_follow_the_span() {
    assert_eq!(
        md("[code lang=php]htmlspecialchars([link:http://php.net/h@title=h])[/code]"),
        "`htmlspecialchars(h)`{:.language-php} ([h](http://php.net/h))"
    );
    assert_eq!(
        html("[code lang=php]f([link:http://php.net/h@title=h])[/code]"),
        "<p><code class=\"language-php\">f(h)</code> (<a href=\"http://php.net/h\" rel=\"nofollow noopener \
         noreferrer\">h</a>)</p>\n"
    );
}

#[test]
fn unclosed_code_is_linear() {
    let content = "[code]".repeat(5000);
    assert_eq!(md(&content), r"\[code\]".repeat(5000));
}

#[test]
fn unclosed_code_arguments_are_linear() {
    let content = "[code x".repeat(50_000) + "]";
    assert!(md(&content).starts_with(r"\[code x\[code x"));
}

#[test]
fn many_declined_directives_are_linear() {
    let content = "[link:a".repeat(50_000) + "]";
    assert!(md(&content).starts_with(r"\[link\:a\[link\:a"));
}

#[test]
fn directive_parameters_are_limited_to_1024_characters() {
    let url = format!("http://a.de/{}", "x".repeat(1012));
    assert!(html(&format!("[link:{url}]")).contains("<a href="));
    assert!(!html(&format!("[link:{url}x]")).contains("<a href="));
}

#[test]
fn urls_with_unknown_schemes_stay_text() {
    assert_eq!(html("[link:javascript:alert(1)]"), "<p>[link:javascript:alert(1)]</p>\n");
    assert_eq!(html("[image:data:image/png;base64,AA]"), "<p>[image:data:image/png;base64,AA]</p>\n");
    assert_eq!(html("[link:file:///etc/passwd]"), "<p>[link:file:///etc/passwd]</p>\n");
    assert_eq!(md("[link:mailto:a@b.de]"), r"[mailto\:a\@b\.de](mailto:a@b.de)");
    assert_eq!(md("[link:ftp://a.de/]"), r"[ftp\:\/\/a\.de\/](ftp://a.de/)");
}

#[test]
fn entity_newlines_do_not_break_structure() {
    assert_eq!(html("[code]a&#10;&#10;# H[/code]"), "<p><code>a  # H</code></p>\n");

    let quoted = html("\u{7f}[code]a<br />\u{7f}b&#10;~~~~~[/code]<br />\u{7f}c");
    assert!(quoted.ends_with("<p>c</p>\n</blockquote>\n"), "{quoted}");
    assert!(quoted.contains("b\n~~~~~\n</code>"), "{quoted}");

    assert_eq!(
        html("[link:http://a.de/&#10;x]"),
        "<p><a href=\"http://a.de/%20x\" rel=\"nofollow noopener noreferrer\">http://a.de/ x</a></p>\n"
    );
}

#[test]
fn whitespace_only_code_stays_text() {
    assert_eq!(html("[code] [/code]"), "<p>[code] [/code]</p>\n");
    assert_eq!(md("[code]<br />[/code]"), "\\[code\\]  \n\\[\\/code\\]");
}
