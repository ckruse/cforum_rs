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

use comrak::nodes::{AstNode, NodeLink, NodeValue};
use comrak::{Arena, Node, parse_document};

use crate::protect::{MENTION_END, MENTION_START, hide, protect, sanitize};
use crate::{Mention, ast, fixes, options};

#[cfg(test)]
mod tests;

const MAX_CANDIDATE_LENGTH: usize = 60;
const MAX_CANDIDATES: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionCandidate {
    pub text: String,
    pub in_quote: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Site<'a> {
    offset: usize,
    mention: Option<Mention<'a>>,
}

pub fn tokenize<'a>(content: &str, mentions: Option<&[Mention<'a>]>) -> (String, Vec<Site<'a>>) {
    let mentions = mentions.map(by_length);
    let mut out = String::with_capacity(content.len());
    let mut sites = vec![];
    let mut previous = None;
    let mut rest = content;

    while let Some(c) = rest.chars().next() {
        let offset = content.len() - rest.len();

        if c == '@' && rest[1..].starts_with('@') {
            out.push_str("@@");
            previous = Some('@');
            rest = &rest[2..];
            continue;
        }

        if c == '@' && previous.is_none_or(is_boundary) {
            let mention = mentions
                .as_deref()
                .and_then(|mentions| match_mention(&rest[1..], mentions));

            if mentions.is_none() || mention.is_some() {
                out.push(MENTION_START);
                out.push_str(&sites.len().to_string());
                out.push(MENTION_END);
                out.push('@');
                sites.push(Site { offset, mention });

                if let Some(mention) = mention {
                    out.extend(mention.name.chars().map(hide));
                    previous = mention.name.chars().last();
                    rest = &rest[1 + mention.name.len()..];
                } else {
                    previous = Some('@');
                    rest = &rest[1..];
                }

                continue;
            }
        }

        out.push(c);
        previous = Some(c);
        rest = &rest[c.len_utf8()..];
    }

    (out, sites)
}

pub fn link<'a>(arena: &'a Arena<'a>, root: Node<'a>, sites: &[Site<'_>]) {
    for node in texts(root) {
        let text = match &node.data().value {
            NodeValue::Text(text) => text.to_string(),
            _ => continue,
        };

        if !text.contains(MENTION_START) {
            continue;
        }

        let mut pending = String::new();
        let mut rest = text.as_str();

        while let Some((before, token)) = rest.split_once(MENTION_START) {
            pending.push_str(before);

            let Some((index, after)) = token.split_once(MENTION_END) else {
                pending.push(MENTION_START);
                rest = token;
                continue;
            };

            let mention = index
                .parse::<usize>()
                .ok()
                .and_then(|index| sites.get(index))
                .and_then(|site| site.mention);

            let hidden = mention.map(|mention| format!("@{}", mention.name.chars().map(hide).collect::<String>()));

            match (mention, hidden) {
                (Some(mention), Some(hidden)) if after.starts_with(&hidden) => {
                    if !pending.is_empty() {
                        node.insert_before(text_node(arena, &pending));
                        pending.clear();
                    }

                    node.insert_before(mention_node(arena, &mention));
                    rest = &after[hidden.len()..];
                }
                _ => {
                    pending.push(MENTION_START);
                    pending.push_str(index);
                    pending.push(MENTION_END);
                    rest = after;
                }
            }
        }

        pending.push_str(rest);

        if pending.is_empty() {
            node.detach();
        } else {
            node.data_mut().value = NodeValue::Text(pending.into());
        }
    }
}

pub fn mention_candidates(content: &str) -> Vec<MentionCandidate> {
    let content = sanitize(content);
    let (tokenized, sites) = tokenize(&content, None);
    let body = protect(&fixes::manual_fixes(&tokenized), false);

    let arena = Arena::new();
    let root = parse_document(&arena, &body, &options(false));

    let mut found = texts(root)
        .into_iter()
        .flat_map(|node| {
            let in_quote = node
                .ancestors()
                .any(|a| matches!(a.data().value, NodeValue::BlockQuote));

            token_indices(node).into_iter().map(move |index| (index, in_quote))
        })
        .filter_map(|(index, in_quote)| {
            let site = sites.get(index)?;
            let text = candidate_text(&content[site.offset + 1..])?;
            Some((index, MentionCandidate { text, in_quote }))
        })
        .collect::<Vec<_>>();

    found.sort_by_key(|(index, _)| *index);
    found.dedup_by_key(|(index, _)| *index);
    found.truncate(MAX_CANDIDATES);

    found.into_iter().map(|(_, candidate)| candidate).collect()
}

fn by_length<'a>(mentions: &[Mention<'a>]) -> Vec<Mention<'a>> {
    let mut sorted = mentions.to_vec();
    sorted.sort_by(|a, b| a.name.cmp(b.name));
    sorted.dedup_by(|a, b| a.name == b.name);
    sorted.sort_by_key(|mention| std::cmp::Reverse(mention.name.chars().count()));

    sorted
}

fn match_mention<'a>(rest: &str, mentions: &[Mention<'a>]) -> Option<Mention<'a>> {
    mentions.iter().copied().find(|mention| {
        let Some(after) = rest.strip_prefix(mention.name) else {
            return false;
        };

        let next = after.chars().next();
        !(mention.name.chars().last().is_some_and(is_word_char) && next.is_some_and(is_word_char))
    })
}

fn is_boundary(c: char) -> bool {
    !is_word_char(c) && !matches!(c, '/' | '.' | ':' | '@' | '\\')
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn texts<'a>(root: Node<'a>) -> Vec<Node<'a>> {
    root.descendants()
        .filter(|node| matches!(node.data().value, NodeValue::Text(_)))
        .filter(|node| {
            !node
                .ancestors()
                .any(|a| matches!(a.data().value, NodeValue::Link(_) | NodeValue::Image(_)))
        })
        .collect()
}

fn token_indices(node: Node<'_>) -> Vec<usize> {
    let NodeValue::Text(text) = &node.data().value else {
        return vec![];
    };

    text.split(MENTION_START)
        .skip(1)
        .filter_map(|token| token.split_once(MENTION_END)?.0.parse().ok())
        .collect()
}

fn candidate_text(rest: &str) -> Option<String> {
    let text = rest
        .chars()
        .take_while(|&c| !matches!(c, '`' | '\n' | '\r'))
        .take(MAX_CANDIDATE_LENGTH)
        .collect::<String>();

    if !text.chars().next().is_some_and(|c| !c.is_whitespace()) {
        return None;
    }

    Some(text.trim_end().to_owned())
}

fn text_node<'a>(arena: &'a Arena<'a>, text: &str) -> Node<'a> {
    arena.alloc(AstNode::from(NodeValue::Text(text.to_owned().into())))
}

fn mention_node<'a>(arena: &'a Arena<'a>, mention: &Mention<'_>) -> Node<'a> {
    let link =
        arena.alloc(AstNode::from(NodeValue::Link(Box::new(NodeLink::new(format!("/users/{}", mention.user_id), "")))));

    link.append(text_node(arena, &format!("@{}", mention.name)));

    for class in ["mention", "registered-user"]
        .into_iter()
        .chain(mention.classes.split_whitespace())
    {
        ast::add_class(link, class);
    }

    link
}
