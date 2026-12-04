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

use std::collections::HashSet;
use std::sync::LazyLock;

use comrak::arena_tree::NodeEdge;
use comrak::nodes::{AstNode, Attributes, NodeValue};
use comrak::{Arena, Node};
use regex::Regex;

static IAL_ITEM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?:^|\s+)(?:(\.[0-9A-Za-z_][0-9A-Za-z_.-]*)|(#[0-9A-Za-z_][0-9A-Za-z_-]*)|(@[0-9A-Za-z_][0-9A-Za-z_-]+)|([0-9A-Za-z_][0-9A-Za-z_-]+)=([0-9A-Za-z_][0-9A-Za-z_-]*|"[^"]+"|'[^']+'))"#,
    )
    .unwrap()
});
static INLINE_IAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{:([^}]{1,1024})\}").unwrap());
static BLOCK_IAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\{:([^}]+)\}\s*$").unwrap());

const MAX_DEPTH: usize = 100;

type Pairs = Vec<(String, String)>;

pub fn postprocess<'a>(arena: &'a Arena<'a>, root: Node<'a>) {
    merge_texts(root);
    block_ials(root);
    inline_ials(arena, root);
    hard_breaks(arena, root);
    fence_classes(root);
}

pub fn pairs(node: Node<'_>) -> Pairs {
    node.data().attrs.as_ref().map(|a| a.pairs.clone()).unwrap_or_default()
}

pub fn add_class(node: Node<'_>, class: &str) {
    let mut pairs = pairs(node);
    add_class_to(&mut pairs, class);
    set_pairs(node, pairs);
}

fn set_pairs(node: Node<'_>, pairs: Pairs) {
    let mut attrs = Attributes::default();
    attrs.pairs = pairs;
    node.data_mut().attrs = Some(Box::new(attrs));
}

fn add_class_to(pairs: &mut Pairs, class: &str) {
    let index = if let Some(index) = pairs.iter().position(|(k, _)| k == "class") {
        index
    } else {
        pairs.push(("class".to_owned(), String::new()));
        pairs.len() - 1
    };

    let mut classes = pairs[index].1.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    if pairs[index].1.is_empty() || pairs[index].1.starts_with(char::is_whitespace) {
        classes.insert(0, String::new());
    }
    classes.push(class.trim_start().trim_start_matches('.').to_owned());

    let mut seen = HashSet::new();
    let unique = classes
        .into_iter()
        .filter(|class| seen.insert(class.clone()))
        .collect::<Vec<_>>();

    pairs[index].1 = unique.join(" ").trim().to_owned();
}

fn parse_ial(ial: &str) -> Pairs {
    let mut pairs: Pairs = vec![];
    let mut classes: Vec<&str> = vec![];

    for captures in IAL_ITEM.captures_iter(ial) {
        if let Some(class) = captures.get(1) {
            let allowed = class
                .as_str()
                .split('.')
                .filter(|class| allowed_class(class))
                .collect::<Vec<_>>();

            if allowed.is_empty() {
                continue;
            }

            if classes.is_empty() {
                pairs.push(("class".to_owned(), String::new()));
            }
            classes.extend(allowed);
        } else if let Some(lang) = captures.get(3) {
            let value = lang.as_str()[1..].to_owned();

            if let Some(pair) = pairs.iter_mut().find(|(k, _)| k == "lang") {
                pair.1 = value;
            } else {
                pairs.push(("lang".to_owned(), value));
            }
        }
    }

    if let Some(pair) = pairs.iter_mut().find(|(k, _)| k == "class") {
        pair.1 = classes.join(" ");
    }

    pairs
}

fn allowed_class(class: &str) -> bool {
    matches!(class, "good" | "bad" | "code-links")
        || class.strip_prefix("language-").is_some_and(|lang| !lang.is_empty())
}

fn merge_ial(node: Node<'_>, ial: &Pairs) {
    let mut pairs = pairs(node);

    for (key, value) in ial {
        if key == "class" {
            add_class_to(&mut pairs, value);
        } else {
            pairs.push((key.clone(), value.clone()));
        }
    }

    set_pairs(node, pairs);
}

fn text_of(node: Node<'_>) -> Option<String> {
    match &node.data().value {
        NodeValue::Text(text) => Some(text.to_string()),
        _ => None,
    }
}

fn merge_texts(root: Node<'_>) {
    for node in root.descendants() {
        let Some(text) = text_of(node) else {
            continue;
        };
        if node.parent().is_none() {
            continue;
        }

        let mut merged = text;
        let mut changed = false;
        while let Some(next) = node.next_sibling()
            && let Some(next_text) = text_of(next)
        {
            merged.push_str(&next_text);
            next.detach();
            changed = true;
        }

        if changed {
            node.data_mut().value = NodeValue::Text(merged.into());
        }
    }
}

fn block_ials(root: Node<'_>) {
    let paragraphs = root
        .descendants()
        .filter(|n| matches!(n.data().value, NodeValue::Paragraph))
        .collect::<Vec<_>>();

    for paragraph in paragraphs {
        let Some(first) = paragraph.first_child() else {
            continue;
        };
        let Some(text) = text_of(first) else {
            continue;
        };
        let next = first.next_sibling();
        if next.is_some_and(|n| !matches!(n.data().value, NodeValue::SoftBreak)) {
            continue;
        }
        let Some(captures) = BLOCK_IAL.captures(&text) else {
            continue;
        };

        let ial = parse_ial(&captures[1]);
        let target = paragraph.previous_sibling().or_else(|| {
            paragraph
                .parent()
                .filter(|p| !matches!(p.data().value, NodeValue::Document))
        });
        if let Some(target) = target {
            merge_ial(target, &ial);
        }

        first.detach();
        if let Some(next) = next {
            next.detach();
        }
        if paragraph.first_child().is_none() {
            paragraph.detach();
        }
    }
}

fn inline_ials<'a>(arena: &'a Arena<'a>, root: Node<'a>) {
    let texts = root.descendants().filter(|n| text_of(n).is_some()).collect::<Vec<_>>();
    let mut pieces = vec![];
    let mut rests = HashSet::new();

    for node in texts {
        let text = text_of(node).unwrap_or_default();
        let matches = INLINE_IAL
            .captures_iter(&text)
            .filter(|c| !c[1].trim().is_empty())
            .filter_map(|c| {
                let whole = c.get(0)?;
                Some((whole.start(), whole.end(), parse_ial(c[1].trim())))
            })
            .collect::<Vec<_>>();

        if matches.is_empty() {
            continue;
        }

        let mut current = node;
        let mut last = 0;
        pieces.push(node);

        for (index, (start, end, ial)) in matches.into_iter().enumerate() {
            set_text(current, &text[last..start]);
            if index == 0 {
                apply_inline_ial(current, &ial, &rests);
            }

            let rest = arena.alloc(AstNode::from(NodeValue::Text(String::new().into())));
            current.insert_after(rest);
            rests.insert(std::ptr::from_ref(rest));
            pieces.push(rest);
            current = rest;
            last = end;
        }
        set_text(current, &text[last..]);
    }

    for piece in pieces {
        if text_of(piece).is_some_and(|t| t.is_empty()) {
            piece.detach();
        }
    }
}

fn is_text(node: Node<'_>) -> bool {
    matches!(node.data().value, NodeValue::Text(_) | NodeValue::Escaped)
}

fn set_text(node: Node<'_>, text: &str) {
    node.data_mut().value = NodeValue::Text(text.to_owned().into());
}

fn apply_inline_ial<'a>(at: Node<'a>, ial: &Pairs, rests: &HashSet<*const AstNode<'a>>) {
    let mut sibling = at.previous_sibling();
    while let Some(node) = sibling {
        if rests.contains(&std::ptr::from_ref(node)) {
            return;
        }

        if !is_text(node) {
            if !matches!(node.data().value, NodeValue::SoftBreak | NodeValue::LineBreak) {
                merge_ial(node, ial);
            }
            return;
        }
        sibling = node.previous_sibling();
    }

    if let Some(parent) = at.parent()
        && is_inline_container(parent)
    {
        merge_ial(parent, ial);
    }
}

fn is_inline_container(node: Node<'_>) -> bool {
    matches!(
        node.data().value,
        NodeValue::Emph(_)
            | NodeValue::Strong(_)
            | NodeValue::Strikethrough(_)
            | NodeValue::Link(_)
            | NodeValue::Image(_)
    )
}

fn hard_breaks<'a>(arena: &'a Arena<'a>, root: Node<'a>) {
    let breaks = root
        .descendants()
        .filter(|n| matches!(n.data().value, NodeValue::SoftBreak))
        .collect::<Vec<_>>();

    for soft_break in breaks {
        let Some(previous) = soft_break.previous_sibling() else {
            continue;
        };

        // with escaped_char_spans the backslash is an Escaped node holding the text "\"
        if matches!(previous.data().value, NodeValue::Escaped)
            && previous.first_child().and_then(text_of).as_deref() == Some("\\")
        {
            previous.detach();
        } else if let Some(text) = text_of(previous)
            && let Some(stripped) = text.strip_suffix('\\')
        {
            set_text(previous, stripped);
        } else {
            continue;
        }

        let line_break = arena.alloc(AstNode::from(NodeValue::LineBreak));
        soft_break.insert_before(line_break);
        soft_break.detach();
    }
}

fn fence_classes(root: Node<'_>) {
    for node in root.descendants() {
        let info = match &node.data().value {
            NodeValue::CodeBlock(code) if code.fenced => code.info.clone(),
            _ => continue,
        };

        add_class(node, "block");

        let mut parts = info.splitn(3, ',');
        let lang = parts.next().unwrap_or_default().to_owned();

        if let Some(good_bad) = parts.next().map(str::trim_start)
            && (good_bad == "good" || good_bad == "bad")
        {
            add_class(node, good_bad);

            if let NodeValue::CodeBlock(code) = &mut node.data_mut().value {
                code.info = lang;
            }
        }
    }
}

pub fn limit_depth<'a>(arena: &'a Arena<'a>, root: Node<'a>) {
    let mut depth = 0;
    let mut too_deep = Vec::new();

    for edge in root.traverse() {
        match edge {
            NodeEdge::Start(node) => {
                depth += 1;

                if depth == MAX_DEPTH && node.first_child().is_some() {
                    too_deep.push(node);
                }
            }

            NodeEdge::End(_) => depth -= 1,
        }
    }

    for node in too_deep {
        flatten(arena, node);
    }
}

pub fn paragraphs_only<'a>(arena: &'a Arena<'a>, root: Node<'a>) {
    let blocks = root
        .children()
        .filter(|n| !matches!(n.data().value, NodeValue::Paragraph))
        .collect::<Vec<_>>();

    for block in blocks {
        let paragraph = arena.alloc(AstNode::from(NodeValue::Paragraph));
        let text =
            arena.alloc(AstNode::from(NodeValue::Text(text_content(block.descendants()).trim_end().to_owned().into())));

        paragraph.append(text);
        block.insert_before(paragraph);
        block.detach();
    }
}

fn text_content<'a>(nodes: impl Iterator<Item = Node<'a>>) -> String {
    let mut text = String::new();

    for descendant in nodes {
        match &descendant.data().value {
            NodeValue::Text(literal) => text.push_str(literal),
            NodeValue::Code(code) => text.push_str(&code.literal),
            NodeValue::Math(math) => text.push_str(&math.literal),
            NodeValue::HtmlInline(html) => text.push_str(html),
            NodeValue::CodeBlock(code) => text.push_str(&code.literal),
            NodeValue::SoftBreak | NodeValue::LineBreak => text.push('\n'),
            NodeValue::TableCell if !text.is_empty() && !text.ends_with(char::is_whitespace) => text.push(' '),
            _ => {}
        }
    }

    text
}

fn flatten<'a>(arena: &'a Arena<'a>, node: Node<'a>) {
    let text = text_content(node.descendants().skip(1));

    while let Some(child) = node.first_child() {
        child.detach();
    }

    let text_node = arena.alloc(AstNode::from(NodeValue::Text(text.into())));
    let value = node.data().value.clone();

    if value.contains_inlines() || !value.block() {
        node.append(text_node);
    } else {
        let paragraph = arena.alloc(AstNode::from(NodeValue::Paragraph));
        paragraph.append(text_node);
        node.append(paragraph);
    }
}
