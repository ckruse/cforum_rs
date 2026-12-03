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

use comrak::nodes::NodeValue;
use comrak::{Arena, Node, parse_document};

use crate::protect::{protect, restore, sanitize};
use crate::{ast, fixes, options};

#[cfg(test)]
mod tests;

pub fn plain(markdown: &str) -> String {
    let markdown = fixes::manual_fixes(&sanitize(markdown));
    let body = protect(&markdown, false);

    let arena = Arena::new();
    let root = parse_document(&arena, &body, &options(false));
    ast::limit_depth(&arena, root);

    let mut out = String::with_capacity(markdown.len());
    blocks(root, false, &mut out);

    out
}

fn blocks(parent: Node<'_>, tight: bool, out: &mut String) {
    let mut previous_hidden = false;

    for child in parent.children() {
        let hidden = tight && matches!(child.data().value, NodeValue::Paragraph);

        if previous_hidden && !hidden {
            out.push('\n');
        }

        if hidden {
            inlines(child, out);
        } else {
            block(child, out);
        }

        previous_hidden = hidden;
    }
}

fn block(node: Node<'_>, out: &mut String) {
    let value = node.data().value.clone();

    match value {
        NodeValue::Paragraph | NodeValue::Heading(_) | NodeValue::TableCell => {
            inlines(node, out);
            out.push('\n');
        }

        NodeValue::List(list) => {
            container(node, false, out);

            for item in node.children() {
                container(item, list.tight, out);
                blocks(item, list.tight, out);
                out.push('\n');
            }

            out.push('\n');
        }

        NodeValue::DescriptionList => {
            container(node, false, out);

            for item in node.children() {
                let tight = match &item.data().value {
                    NodeValue::DescriptionItem(item) => item.tight,
                    _ => false,
                };

                for part in item.children() {
                    if matches!(part.data().value, NodeValue::DescriptionTerm) {
                        for paragraph in part.children() {
                            inlines(paragraph, out);
                        }
                    } else {
                        container(part, tight, out);
                        blocks(part, tight, out);
                    }

                    out.push('\n');
                }
            }

            out.push('\n');
        }

        NodeValue::CodeBlock(code) => out.push_str(&text(&code.literal)),
        NodeValue::HtmlBlock(html) => out.push_str(&text(&html.literal)),
        NodeValue::ThematicBreak(_) => out.push('\n'),

        NodeValue::MathBlock(math) => {
            out.push_str(&text(&math.literal));
            out.push('\n');
        }

        NodeValue::BlockQuote | NodeValue::Table(_) | NodeValue::TableRow(_) | NodeValue::FootnoteDefinition(_) => {
            container(node, false, out);

            if matches!(value, NodeValue::TableRow(_)) {
                for cell in node.children() {
                    block(cell, out);
                }
            } else {
                blocks(node, false, out);
            }

            out.push('\n');
        }

        _ => blocks(node, false, out),
    }
}

fn container(node: Node<'_>, tight: bool, out: &mut String) {
    let inline_first = match node.first_child() {
        None => true,
        Some(first) => tight && matches!(first.data().value, NodeValue::Paragraph),
    };

    if !inline_first {
        out.push('\n');
    }
}

fn inlines(parent: Node<'_>, out: &mut String) {
    for child in parent.children() {
        inline(child, out);
    }
}

fn inline(node: Node<'_>, out: &mut String) {
    let value = node.data().value.clone();

    match value {
        NodeValue::Text(literal) => out.push_str(&text(&literal)),
        NodeValue::Code(code) => out.push_str(&text(&code.literal)),
        NodeValue::HtmlInline(html) | NodeValue::Raw(html) => out.push_str(&text(&html)),
        NodeValue::Math(math) => out.push_str(&text(&math.literal)),
        NodeValue::SoftBreak | NodeValue::LineBreak => out.push('\n'),
        NodeValue::FootnoteReference(_) => {}

        NodeValue::Image(link) => {
            let mut alt = String::new();
            image_alt(node, &mut alt);

            out.push_str(&text(&format!("{alt} {}", link.title)));
        }

        _ => inlines(node, out),
    }
}

fn image_alt(node: Node<'_>, out: &mut String) {
    for child in node.children() {
        match &child.data().value {
            NodeValue::Text(literal) => out.push_str(literal),
            NodeValue::Image(_) => image_alt(child, out),
            _ => {}
        }
    }
}

fn text(value: &str) -> String {
    restore(value).replace(['<', '>', '&'], " ")
}
