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

use std::sync::LazyLock;

use regex::Regex;

use crate::Mention;

#[cfg(test)]
mod tests;

const MAX_CANDIDATE_LENGTH: usize = 60;
const MAX_CANDIDATES: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionCandidate {
    pub text: String,
    pub in_quote: bool,
}

static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:> *)*\s*(`{3,}|~{3,})(.*)$").unwrap());

pub fn markup(content: &str, mentions: &[Mention]) -> String {
    if mentions.is_empty() {
        return content.to_owned();
    }

    let mut sorted = mentions.to_vec();
    sorted.sort_by(|a, b| a.name.cmp(b.name));
    sorted.dedup_by(|a, b| a.name == b.name);
    sorted.sort_by_key(|mention| std::cmp::Reverse(mention.name.chars().count()));

    let lines = split_lines(content);
    let mut result = Vec::with_capacity(lines.len());
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];

        if fence(line).is_some() {
            if let Some(end) = fenced_block_end(&lines, i) {
                result.extend(lines[i..=end].iter().map(|l| (*l).to_owned()));
                i = end + 1;
            } else {
                // unfinished code block: the fence line is kept, parsing goes on
                result.push(line.to_owned());
                i += 1;
            }

            continue;
        }

        result.push(parse_line(line, &sorted));
        i += 1;
    }

    result.join("\n")
}

pub fn mention_candidates(content: &str) -> Vec<MentionCandidate> {
    let lines = split_lines(content);
    let mut candidates = vec![];
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];

        if fence(line).is_some() {
            i = fenced_block_end(&lines, i).map_or(i + 1, |end| end + 1);
            continue;
        }

        let in_quote = line.trim_start().starts_with('>');

        for text in line_candidates(line) {
            if candidates.len() == MAX_CANDIDATES {
                return candidates;
            }

            candidates.push(MentionCandidate { text, in_quote });
        }

        i += 1;
    }

    candidates
}

fn line_candidates(line: &str) -> Vec<String> {
    let chars = line.chars().collect::<Vec<_>>();
    let mut found = vec![];
    let mut pos = 0;

    while pos < chars.len() {
        match chars[pos] {
            '@' | '\\' if chars.get(pos + 1) == Some(&'@') => pos += 2,

            '@' => {
                let rest = chars[pos + 1..]
                    .iter()
                    .take_while(|&&c| c != '`')
                    .take(MAX_CANDIDATE_LENGTH)
                    .collect::<String>();

                if rest.chars().next().is_some_and(|c| !c.is_whitespace()) {
                    found.push(rest.trim_end().to_owned());
                }

                pos += 1;
            }

            '`' => {
                let (code, next) = skip_code(&chars, pos);
                pos = if code.is_some() { next } else { pos + 1 };
            }

            _ => pos += 1,
        }
    }

    found
}

fn split_lines(content: &str) -> Vec<&str> {
    content.split("\r\n").flat_map(|l| l.split(['\r', '\n'])).collect()
}

fn fenced_block_end(lines: &[&str], start: usize) -> Option<usize> {
    let (open, _) = fence(lines[start])?;

    (start + 1..lines.len()).find(|&j| {
        fence(lines[j]).is_some_and(|(close, rest)| {
            close.starts_with(&open[..1]) && close.len() >= open.len() && rest.trim().is_empty()
        })
    })
}

fn fence(line: &str) -> Option<(&str, &str)> {
    FENCE
        .captures(line)
        .map(|c| (c.get(1).unwrap().as_str(), c.get(2).unwrap().as_str()))
}

fn parse_line(line: &str, mentions: &[Mention]) -> String {
    let chars = line.chars().collect::<Vec<_>>();
    let mut out = String::with_capacity(line.len());
    let mut pos = 0;

    while pos < chars.len() {
        if chars[pos] == '@' && chars.get(pos + 1) == Some(&'@') {
            out.push_str("@@");
            pos += 2;
            continue;
        }

        if chars[pos] == '@'
            && let Some(mention) = match_mention(&chars, pos, mentions)
        {
            out.push_str(&format!(
                "[@{}](/users/{}){{: .mention .registered-user {}}}",
                escape_name(mention.name),
                mention.user_id,
                mention.classes
            ));
            pos += 1 + mention.name.chars().count();

            continue;
        }

        if chars[pos] == '`' {
            let (code, next) = skip_code(&chars, pos);

            if let Some(code) = code {
                out.push_str(&code);
                pos = next;
            } else {
                // unterminated code span: keep the backtick, continue after it
                out.push('`');
                pos += 1;
            }

            continue;
        }

        out.push(chars[pos]);
        pos += 1;
    }

    out
}

fn match_mention<'a>(chars: &[char], pos: usize, mentions: &[Mention<'a>]) -> Option<Mention<'a>> {
    mentions.iter().copied().find(|mention| {
        let name = mention.name.chars().collect::<Vec<_>>();
        let Some(candidate) = chars.get(pos + 1..pos + 1 + name.len()) else {
            return false;
        };

        if candidate != name.as_slice() {
            return false;
        }

        let next = chars.get(pos + 1 + name.len()).copied();
        !(name.last().copied().is_some_and(is_word_char) && next.is_some_and(is_word_char))
    })
}

fn escape_name(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len());

    for c in name.chars() {
        if c.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(c);
    }

    escaped
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn skip_code(chars: &[char], pos: usize) -> (Option<String>, usize) {
    let mut code = String::from("`");
    let mut i = pos + 1;

    while i < chars.len() {
        if chars[i] == '`' {
            code.push('`');
            return (Some(code), i + 1);
        }

        if chars[i] == '\\' && chars.get(i + 1) == Some(&'`') {
            code.push_str("\\`");
            i += 2;
            continue;
        }

        code.push(chars[i]);
        i += 1;
    }

    (None, i)
}
