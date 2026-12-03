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

use comrak::Node;
use comrak::nodes::{ListType, NodeCodeBlock, NodeLink, NodeValue, TableAlignment};
use url::Url;

use crate::protect::restore;
use crate::{Config, Mention, ast};

const FOOTNOTE_LABEL: &str = "Fußnote";
const FOOTNOTE_BACKREF_LABEL: &str = "Zurück zum Text";
const CODE_BLOCK_LABEL: &str = "Codeblock";
const TABLE_LABEL: &str = "Tabelle";
const NEW_TAB_HINT: &str = "<span class=\"visually-hidden\"> (öffnet in neuem Tab)</span>";

pub struct Renderer<'c> {
    config: &'c Config,
    doc_id: Option<&'c str>,
    mentions: &'c [Mention<'c>],
}

impl<'c> Renderer<'c> {
    pub fn new(config: &'c Config, doc_id: Option<&'c str>, mentions: &'c [Mention<'c>]) -> Self {
        Self {
            config,
            doc_id,
            mentions,
        }
    }

    pub fn document(&self, root: Node<'_>, out: &mut String) {
        self.blocks(root, out, false);
    }

    pub fn footnotes(&self, root: Node<'_>, out: &mut String) {
        let footnotes = root
            .children()
            .filter(|n| matches!(n.data().value, NodeValue::FootnoteDefinition(_)))
            .collect::<Vec<_>>();

        if !footnotes.is_empty() {
            out.push_str(
                "<hr class=\"footnotes-sep\">\n<section class=\"footnotes\">\n<ol class=\"footnotes-list\">\n",
            );

            for (index, footnote) in footnotes.into_iter().enumerate() {
                self.footnote(footnote, index + 1, out);
            }

            out.push_str("</ol>\n</section>\n");
        }
    }

    pub fn inline_document(&self, root: Node<'_>, out: &mut String) {
        for (index, paragraph) in root
            .children()
            .filter(|n| matches!(n.data().value, NodeValue::Paragraph))
            .enumerate()
        {
            if index > 0 {
                out.push('\n');
            }
            self.inlines(paragraph, out);
        }
    }

    fn blocks(&self, parent: Node<'_>, out: &mut String, tight: bool) {
        let mut previous_hidden = false;

        for child in parent.children() {
            if matches!(child.data().value, NodeValue::FootnoteDefinition(_)) {
                continue;
            }

            let hidden = tight && matches!(child.data().value, NodeValue::Paragraph);
            if previous_hidden && !hidden {
                out.push('\n');
            }

            if hidden {
                self.inlines(child, out);
            } else {
                self.block(child, out);
            }

            previous_hidden = hidden;
        }
    }

    fn open_container(&self, node: Node<'_>, tag: &str, extra: &[(String, String)], tight: bool, out: &mut String) {
        out.push('<');
        out.push_str(tag);
        attributes(extra, out);
        attributes(&ast::pairs(node), out);
        out.push('>');

        let inline_first = match node.first_child() {
            None => true,
            Some(first) => tight && matches!(first.data().value, NodeValue::Paragraph),
        };

        if !inline_first {
            out.push('\n');
        }
    }

    fn block(&self, node: Node<'_>, out: &mut String) {
        let value = node.data().value.clone();

        match value {
            NodeValue::Paragraph => {
                self.tag_open(node, "p", out);
                self.inlines(node, out);
                out.push_str("</p>\n");
            }

            NodeValue::Heading(heading) => {
                let level = (heading.level + self.config.header_start_index - 1).min(6);
                let tag = format!("h{level}");
                self.tag_open(node, &tag, out);
                self.inlines(node, out);
                out.push_str(&format!("</{tag}>"));
            }

            NodeValue::BlockQuote => {
                self.open_container(node, "blockquote", &[], false, out);
                self.blocks(node, out, false);
                out.push_str("</blockquote>\n");
            }

            NodeValue::List(list) => {
                let (tag, extra) = match list.list_type {
                    ListType::Bullet => ("ul", vec![]),
                    ListType::Ordered if list.start != 1 => ("ol", vec![("start".to_owned(), list.start.to_string())]),
                    ListType::Ordered => ("ol", vec![]),
                };

                self.open_container(node, tag, &extra, false, out);

                for item in node.children() {
                    self.open_container(item, "li", &[], list.tight, out);
                    self.blocks(item, out, list.tight);
                    out.push_str("</li>\n");
                }

                out.push_str(&format!("</{tag}>\n"));
            }

            NodeValue::DescriptionList => {
                self.open_container(node, "dl", &[], false, out);
                for item in node.children() {
                    let tight = match &item.data().value {
                        NodeValue::DescriptionItem(item) => item.tight,
                        _ => false,
                    };

                    for part in item.children() {
                        let is_term = matches!(part.data().value, NodeValue::DescriptionTerm);

                        if is_term {
                            self.tag_open(part, "dt", out);
                            for paragraph in part.children() {
                                self.inlines(paragraph, out);
                            }

                            out.push_str("</dt>\n");
                        } else {
                            self.open_container(part, "dd", &[], tight, out);
                            self.blocks(part, out, tight);
                            out.push_str("</dd>\n");
                        }
                    }
                }

                out.push_str("</dl>\n");
            }

            NodeValue::CodeBlock(code) => self.code_block(node, &code, out),

            NodeValue::HtmlBlock(html) => {
                if self.config.html {
                    out.push_str(&restore(&html.literal));
                } else {
                    out.push_str("<p>");
                    out.push_str(&escape(html.literal.trim_end()));
                    out.push_str("</p>\n");
                }
            }

            NodeValue::ThematicBreak(_) => {
                self.tag_open(node, "hr", out);
                out.push('\n');
            }

            NodeValue::Table(table) => {
                out.push_str(&format!(
                    "<div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"{TABLE_LABEL}\">"
                ));
                self.tag_open(node, "table", out);
                out.push('\n');

                let mut rows = node.children();
                if let Some(header) = rows.next() {
                    out.push_str("<thead>\n");
                    self.table_row(header, &table.alignments, "th", out);
                    out.push_str("</thead>\n");
                }

                let body = rows.collect::<Vec<_>>();
                if !body.is_empty() {
                    out.push_str("<tbody>\n");

                    for row in body {
                        self.table_row(row, &table.alignments, "td", out);
                    }

                    out.push_str("</tbody>\n");
                }

                out.push_str("</table>\n</div>\n");
            }

            NodeValue::MathBlock(math) => {
                out.push_str("<p><code class=\"math-source math-display\">$$");
                out.push_str(&escape(&math.literal));
                out.push_str("$$</code></p>\n");
            }

            _ => self.blocks(node, out, false),
        }
    }

    fn tag_open(&self, node: Node<'_>, tag: &str, out: &mut String) {
        out.push('<');
        out.push_str(tag);
        attributes(&ast::pairs(node), out);
        out.push('>');
    }

    fn table_row(&self, row: Node<'_>, alignments: &[TableAlignment], tag: &str, out: &mut String) {
        out.push_str("<tr>\n");

        for (index, cell) in row.children().enumerate() {
            let style = match alignments.get(index) {
                Some(TableAlignment::Left) => " style=\"text-align:left\"",
                Some(TableAlignment::Center) => " style=\"text-align:center\"",
                Some(TableAlignment::Right) => " style=\"text-align:right\"",
                _ => "",
            };

            out.push_str(&format!("<{tag}{style}>"));
            self.inlines(cell, out);
            out.push_str(&format!("</{tag}>\n"));
        }

        out.push_str("</tr>\n");
    }

    fn code_block(&self, node: Node<'_>, code: &NodeCodeBlock, out: &mut String) {
        if !code.fenced {
            self.tag_open(node, "pre", out);
            out.push_str("<code>");
            out.push_str(&escape(&code.literal));
            out.push_str("</code></pre>\n");

            return;
        }

        let info = restore(code.info.trim()).into_owned();
        let lang = info.split_whitespace().next().unwrap_or_default();

        let label = if lang.is_empty() {
            CODE_BLOCK_LABEL.to_owned()
        } else {
            format!("{CODE_BLOCK_LABEL} ({lang})")
        };

        out.push_str(&format!("<pre class=\"code-block\" tabindex=\"0\" aria-label=\"{}\"><code", escape(&label)));

        let mut pairs = ast::pairs(node);
        if !lang.is_empty() {
            let class = format!("language-{lang}");

            if let Some(pair) = pairs.iter_mut().find(|(k, _)| k == "class") {
                pair.1 = format!("{} {class}", pair.1);
            } else {
                pairs.push(("class".to_owned(), class));
            }
        }

        attributes(&pairs, out);

        out.push('>');
        out.push_str(&escape(&code.literal));
        out.push_str("</code></pre>\n");
    }

    fn footnote(&self, node: Node<'_>, number: usize, out: &mut String) {
        let references = match &node.data().value {
            NodeValue::FootnoteDefinition(footnote) => footnote.total_references.max(1),
            _ => 1,
        };
        let id = self.footnote_id(number);
        out.push_str(&format!("<li id=\"fn{id}\" class=\"footnote-item\">"));

        let mut backrefs = String::new();
        for sub in 0..references {
            let ref_id = if sub > 0 { format!("{id}:{sub}") } else { id.clone() };
            backrefs.push_str(&format!(
                " <a href=\"#fnref{ref_id}\" class=\"footnote-backref\" \
                 aria-label=\"{FOOTNOTE_BACKREF_LABEL}\">\u{21a9}\u{fe0e}</a>"
            ));
        }

        let mut content = String::new();
        self.blocks(node, &mut content, false);

        let last_is_paragraph = node
            .last_child()
            .is_some_and(|n| matches!(n.data().value, NodeValue::Paragraph));

        if last_is_paragraph && let Some(stripped) = content.strip_suffix("</p>\n") {
            out.push_str(stripped);
            out.push_str(&backrefs);
            out.push_str("</p>\n");
        } else {
            out.push_str(&content);
            out.push_str(&backrefs);
        }

        out.push_str("</li>\n");
    }

    fn footnote_id(&self, number: usize) -> String {
        match self.doc_id {
            Some(doc_id) => format!("-{doc_id}-{number}"),
            None => number.to_string(),
        }
    }

    fn inlines(&self, parent: Node<'_>, out: &mut String) {
        for child in parent.children() {
            self.inline(child, out);
        }
    }

    fn inline(&self, node: Node<'_>, out: &mut String) {
        let value = node.data().value.clone();

        match value {
            NodeValue::Text(text) => out.push_str(&escape(&text)),
            NodeValue::SoftBreak => out.push('\n'),
            NodeValue::LineBreak => out.push_str("<br>\n"),

            NodeValue::Code(code) => {
                self.tag_open(node, "code", out);
                out.push_str(&escape(&code.literal));
                out.push_str("</code>");
            }

            NodeValue::HtmlInline(html) => {
                if self.config.html {
                    out.push_str(&restore(&html));
                } else {
                    out.push_str(&escape(&html));
                }
            }

            NodeValue::Emph(_) => self.inline_tag(node, "em", out),
            NodeValue::Strong(_) => self.inline_tag(node, "strong", out),
            NodeValue::Strikethrough(_) => self.inline_tag(node, "s", out),
            NodeValue::Link(link) => self.link(node, &link, out),
            NodeValue::Image(link) => self.image(node, &link, out),

            NodeValue::FootnoteReference(reference) => {
                let id = self.footnote_id(reference.ix as usize);
                let sub = reference.ref_num.saturating_sub(1);

                let (ref_id, caption) = if sub > 0 {
                    (format!("{id}:{sub}"), format!("{}:{sub}", reference.ix))
                } else {
                    (id.clone(), reference.ix.to_string())
                };

                let number = reference.ix;
                out.push_str(&format!("<sup class=\"footnote-ref\"><a href=\"#fn{id}\" id=\"fnref{ref_id}\""));
                out.push_str(&format!(" aria-label=\"{FOOTNOTE_LABEL} {number}\">[{caption}]</a></sup>"));
            }

            NodeValue::Math(math) => {
                if math.display_math {
                    if stands_alone(node) {
                        out.push_str("<code class=\"math-source math-display\">$$");
                    } else {
                        out.push_str("<code class=\"math-source\">$$");
                    }
                    out.push_str(&escape(&math.literal));
                    out.push_str("$$</code>");
                } else {
                    out.push('$');
                    out.push_str(&escape(&math.literal));
                    out.push('$');
                }
            }

            NodeValue::Raw(raw) => out.push_str(&escape(&raw)),
            _ => self.inlines(node, out),
        }
    }

    fn inline_tag(&self, node: Node<'_>, tag: &str, out: &mut String) {
        self.tag_open(node, tag, out);
        self.inlines(node, out);
        out.push_str(&format!("</{tag}>"));
    }

    fn link(&self, node: Node<'_>, link: &NodeLink, out: &mut String) {
        let url = link_url(&link.url);

        if !valid_link(&url) {
            out.push('[');
            self.inlines(node, out);
            out.push_str("](");
            out.push_str(&escape(&url));
            out.push(')');
            return;
        }

        let href = normalize_link(&url);
        out.push_str("<a href=\"");
        out.push_str(&escape(&href));
        out.push('"');
        title(&link.title, out);
        attributes(&ast::pairs(node), out);

        if self.config.link_target_blank {
            out.push_str(" target=\"_blank\"");
        }

        out.push_str(" rel=\"");
        if self.nofollow(&href) {
            out.push_str("nofollow ");
        }
        out.push_str("noopener noreferrer\">");

        self.inlines(node, out);
        if let Some(status) = self.mention_status(node, &href) {
            out.push_str("<span class=\"visually-hidden\"> (");
            out.push_str(&escape(status));
            out.push_str(")</span>");
        }

        if self.config.link_target_blank {
            out.push_str(NEW_TAB_HINT);
        }

        out.push_str("</a>");
    }

    fn mention_status(&self, node: Node<'_>, href: &str) -> Option<&str> {
        let is_mention = ast::pairs(node)
            .iter()
            .any(|(key, value)| key == "class" && value.split_whitespace().any(|class| class == "mention"));

        if !is_mention {
            return None;
        }

        let user_id = href.strip_prefix("/users/")?.parse::<i64>().ok()?;
        self.mentions
            .iter()
            .find(|mention| mention.user_id == user_id)
            .map(|mention| mention.status)
            .filter(|status| !status.is_empty())
    }

    fn nofollow(&self, href: &str) -> bool {
        let Some(allowlist) = &self.config.follow_allowlist else {
            return true;
        };

        match Url::options().base_url(Some(&self.config.base)).parse(href) {
            Ok(url) => {
                let mut host = url.host_str().unwrap_or_default().to_owned();

                if let Some(port) = url.port() {
                    host.push_str(&format!(":{port}"));
                }

                !allowlist.is_match(&host)
            }

            Err(_) => true,
        }
    }

    fn image(&self, node: Node<'_>, link: &NodeLink, out: &mut String) {
        let url = link_url(&link.url);
        let alt = alt_text(node);

        if !valid_link(&url) {
            out.push_str("![");
            out.push_str(&escape(&alt));
            out.push_str("](");
            out.push_str(&escape(&url));
            out.push(')');
            return;
        }

        out.push_str("<img src=\"");
        out.push_str(&escape(&normalize_link(&url)));
        out.push_str("\" alt=\"");
        out.push_str(&escape(&alt));
        out.push('"');
        title(&link.title, out);
        attributes(&ast::pairs(node), out);
        out.push_str(" loading=\"lazy\">");
    }
}

fn title(title: &str, out: &mut String) {
    if !title.is_empty() {
        out.push_str(" title=\"");
        out.push_str(&escape(&decode_entities(&restore(title))));
        out.push('"');
    }
}

fn attributes(pairs: &[(String, String)], out: &mut String) {
    for (key, value) in pairs {
        out.push(' ');
        out.push_str(&escape(key));
        out.push_str("=\"");
        out.push_str(&escape(value));
        out.push('"');
    }
}

fn stands_alone(node: Node<'_>) -> bool {
    let in_paragraph = node
        .parent()
        .is_some_and(|p| matches!(p.data().value, NodeValue::Paragraph));

    in_paragraph && node.previous_sibling().is_none() && node.next_sibling().is_none()
}

fn alt_text(node: Node<'_>) -> String {
    let mut alt = String::new();

    for descendant in node.descendants().skip(1) {
        if let NodeValue::Text(text) = &descendant.data().value {
            let in_code = descendant
                .ancestors()
                .any(|a| matches!(a.data().value, NodeValue::Code(_)));

            if !in_code {
                alt.push_str(&restore(text));
            }
        }
    }

    alt
}

fn link_url(url: &str) -> String {
    decode_entities(&restore(url))
}

fn valid_link(url: &str) -> bool {
    let url = url.trim().to_lowercase();
    let bad = ["vbscript:", "javascript:", "file:", "data:"]
        .iter()
        .any(|proto| url.starts_with(proto));

    !bad || ["gif", "png", "jpeg", "webp"]
        .iter()
        .any(|kind| url.starts_with(&format!("data:image/{kind};")))
}

fn normalize_link(url: &str) -> String {
    let bytes = url.as_bytes();
    let mut out = String::with_capacity(url.len());
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];

        if b.is_ascii_alphanumeric() || b";/?:@&=+$,-_.!~*'()#".contains(&b) {
            out.push(b as char);
        } else if b == b'%'
            && bytes.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
            && bytes.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
        {
            out.push_str(&url[i..i + 3]);
            i += 2;
        } else {
            out.push_str(&format!("%{b:02X}"));
        }

        i += 1;
    }

    out
}

fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }

    let mut out = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];

        let decoded = rest.find(';').filter(|&end| end <= 32).and_then(|end| {
            let entity = &rest[1..end];
            let c = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),

                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32)
                }

                _ if entity.starts_with('#') => entity[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            c.map(|c| (c, end))
        });

        if let Some((c, end)) = decoded {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }

    out.push_str(rest);
    out
}

pub fn escape(text: &str) -> String {
    let text = restore(text);
    let mut escaped = String::with_capacity(text.len());

    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            c => escaped.push(c),
        }
    }

    escaped
}
