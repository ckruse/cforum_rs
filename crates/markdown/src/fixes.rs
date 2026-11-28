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

#[cfg(test)]
mod tests;

static QUOTE_PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:> *)+").unwrap());
static BLANK_QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:> *)*\s*$").unwrap());
static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:> *)*\s*(`{3,}|~{3,})").unwrap());
static SPACES_ONLY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:> *)*[ \t\u{a0}]*$").unwrap());
static TRAILING_SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t\u{a0}]+$").unwrap());
static TILDE_FENCE_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:> )*~~~\s*[0-9A-Za-z_]").unwrap());
static TILDE_FENCE_LANG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"~~~(\s*)([0-9A-Za-z_]+)").unwrap());
static SIGNATURE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(^|[^\n])\n-- \n").unwrap());

pub fn manual_fixes(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let mut quote_level = 0;
    let mut fence: Option<String> = None;

    for line in split_lines(text) {
        let current_level = QUOTE_PREFIX.find(line).map_or(0, |m| m.as_str().matches('>').count());

        if current_level < quote_level && !BLANK_QUOTED.is_match(line) {
            out.push_str(&"> ".repeat(current_level));
            out.push('\n');
        } else if current_level > quote_level {
            out.push_str(&"> ".repeat(quote_level));
            out.push('\n');
        }

        quote_level = current_level;

        let mut line = std::borrow::Cow::Borrowed(line);
        let fence_match = FENCE.captures(&line).map(|c| c[1].to_owned());

        if let Some(open) = &fence {
            if let Some(close) = &fence_match
                && close.starts_with(&open[..1])
                && close.len() >= open.len()
            {
                fence = None;
            }
        } else if fence_match.is_some() {
            fence = fence_match;
        } else if line.contains('\u{a0}') && SPACES_ONLY.is_match(&line) {
            // markdown-it (CommonMark 0.31) no longer treats U+00A0 as whitespace; legacy postings
            // have such lines as paragraph separators.
            line = std::borrow::Cow::Owned(TRAILING_SPACES.replace(&line, "").into_owned());
        }

        if TILDE_FENCE_LINE.is_match(&line) {
            line = std::borrow::Cow::Owned(
                TILDE_FENCE_LANG
                    .replace_all(&line, |c: &regex::Captures| {
                        format!("~~~{}{}", c[1].to_lowercase(), c[2].to_lowercase())
                    })
                    .into_owned(),
            );
        }

        out.push_str(&line);
        out.push('\n');
    }

    SIGNATURE.replace(&out, "$1\n\n-- \n").into_owned()
}

fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = vec![];
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                lines.push(&text[start..i]);

                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }

                start = i + 1;
            }

            b'\n' => {
                lines.push(&text[start..i]);
                start = i + 1;
            }

            _ => {}
        }

        i += 1;
    }

    lines.push(&text[start..]);
    lines
}
