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

//! Port of `HtmlEntities.decode/1` (hex package html_entities 0.5.2), which cforum
//! applied to legacy postings.

use std::collections::HashMap;
use std::sync::LazyLock;

#[cfg(test)]
mod tests;

const LIST: &str = include_str!("../../html_entities_list.txt");
const MAX_NAME: usize = 16;

static NAMED: LazyLock<HashMap<&str, char>> = LazyLock::new(|| {
    LIST.lines()
        .filter_map(|line| {
            let mut fields = line.split(',');
            let name = fields.next()?;
            let codepoint = fields.next_back()?.trim().parse().ok()?;
            Some((name, char::from_u32(codepoint)?))
        })
        .collect()
});

fn entity(rest: &str) -> Option<(char, usize)> {
    let bytes = rest.as_bytes();

    // `&#x` needs a hex digit right away (no sign), then `;`.
    if rest.starts_with("#x") && bytes.get(2).is_some_and(u8::is_ascii_hexdigit) {
        let digits = rest[2..].bytes().take_while(u8::is_ascii_hexdigit).count();

        if bytes.get(2 + digits) != Some(&b';') {
            return None;
        }

        let codepoint = u32::from_str_radix(&rest[2..2 + digits], 16).ok()?;

        return char::from_u32(codepoint).map(|c| (c, 2 + digits + 1));
    }

    if let Some(number) = rest.strip_prefix('#') {
        let sign = usize::from(number.starts_with(['+', '-']));
        let digits = number[sign..].bytes().take_while(u8::is_ascii_digit).count();

        if digits == 0 || number.as_bytes().get(sign + digits) != Some(&b';') {
            return None;
        }

        if number.starts_with('-') {
            // negative code points raise in <<n::utf8>>
            return None;
        }

        let codepoint: u32 = number[sign..sign + digits].parse().ok()?;
        return char::from_u32(codepoint).map(|c| (c, 1 + sign + digits + 1));
    }

    let end = rest.bytes().take(MAX_NAME).position(|b| b == b';')?;
    NAMED.get(&rest[..end]).map(|c| (*c, end + 1))
}

pub fn decode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];

        match entity(after) {
            Some((c, used)) => {
                out.push(if c == '\0' { '\u{FFFD}' } else { c });
                rest = &after[used..];
            }

            None => {
                out.push('&');
                rest = after;
            }
        }
    }

    out.push_str(rest);
    out
}
