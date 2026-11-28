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

pub const AMP: char = '\u{2425}';
pub const LT: char = '\u{2426}';
pub const TILDE: char = '\u{2421}';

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

pub fn restore(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains([AMP, LT, TILDE]) {
        return std::borrow::Cow::Borrowed(text);
    }

    std::borrow::Cow::Owned(
        text.chars()
            .map(|c| match c {
                AMP => '&',
                LT => '<',
                TILDE => '~',
                c => c,
            })
            .collect(),
    )
}

fn is_autolink(text: &str) -> bool {
    let Some(end) = text.find('>') else {
        return false;
    };
    let inner = &text[1..end];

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
