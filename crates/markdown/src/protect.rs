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

const PUNCTUATION: &[u8] = b"!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";
const HIDDEN_START: u32 = 0xFDD0;

pub const MENTION_START: char = '\u{1FFFE}';
pub const MENTION_END: char = '\u{1FFFF}';

pub const AMP: char = hide('&');
pub const LT: char = hide('<');
pub const TILDE: char = hide('~');

#[cfg(test)]
mod tests;

pub fn protect(text: &str, html: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let chars = text.char_indices().collect::<Vec<_>>();
    let mut i = 0;

    while i < chars.len() {
        let (pos, c) = chars[i];
        match c {
            '\\' => {
                // escaped characters stay as they are
                out.push(c);

                if let Some(&(_, next)) = chars.get(i + 1) {
                    out.push(next);
                    i += 1;
                }
            }

            '&' if !html => out.push(AMP),
            '<' if !html && !is_autolink(&text[pos..]) => out.push(LT),

            '~' => {
                let run = chars[i..].iter().take_while(|(_, c)| *c == '~').count();
                if run == 1 {
                    out.push(TILDE);
                } else {
                    out.extend(std::iter::repeat_n('~', run));
                    i += run - 1;
                }
            }

            c => out.push(c),
        }

        i += 1;
    }

    out
}

pub const fn hide(c: char) -> char {
    let mut i = 0;

    while i < PUNCTUATION.len() {
        if PUNCTUATION[i] as char == c {
            return match char::from_u32(HIDDEN_START + i as u32) {
                Some(hidden) => hidden,
                None => c,
            };
        }

        i += 1;
    }

    c
}

fn unhide(c: char) -> char {
    (c as u32)
        .checked_sub(HIDDEN_START)
        .and_then(|i| PUNCTUATION.get(i as usize))
        .map_or(c, |&b| b as char)
}

pub fn sanitize(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.chars().any(is_noncharacter) {
        return std::borrow::Cow::Borrowed(text);
    }

    std::borrow::Cow::Owned(text.chars().filter(|&c| !is_noncharacter(c)).collect())
}

fn is_noncharacter(c: char) -> bool {
    let c = c as u32;
    (0xFDD0..=0xFDEF).contains(&c) || c & 0xFFFE == 0xFFFE
}

pub fn restore(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.chars().any(is_noncharacter) {
        return std::borrow::Cow::Borrowed(text);
    }

    let mut out = String::with_capacity(text.len());
    let mut in_token = false;

    for c in text.chars() {
        match c {
            MENTION_START => in_token = true,
            MENTION_END => in_token = false,
            _ if in_token => {}
            c => out.push(unhide(c)),
        }
    }

    std::borrow::Cow::Owned(out)
}

fn is_autolink(text: &str) -> bool {
    let Some(end) = text[1..].find(|c: char| c == '<' || c == '>' || c <= ' ') else {
        return false;
    };
    let inner = &text[1..end + 1];

    if !text[end + 1..].starts_with('>') {
        return false;
    }

    is_url_autolink(inner) || is_email_autolink(inner)
}

fn is_url_autolink(inner: &str) -> bool {
    let Some((scheme, rest)) = inner.split_once(':') else {
        return false;
    };

    let mut scheme_chars = scheme.chars();
    scheme_chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && (2..=32).contains(&scheme.len())
        && scheme_chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
        && !rest.chars().any(|c| c == '<' || c == '>' || c <= ' ')
}

fn is_email_autolink(inner: &str) -> bool {
    let Some((local, domain)) = inner.split_once('@') else {
        return false;
    };

    !local.is_empty()
        && local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".!#$%&'*+/=?^_`{|}~-".contains(c))
        && !domain.is_empty()
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}
