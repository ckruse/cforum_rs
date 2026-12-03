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

pub const SCHEMES: [&str; 4] = ["http", "https", "ftp", "mailto"];

const IMAGE_TYPES: [&str; 4] = ["gif", "png", "jpeg", "webp"];

pub fn allowed(url: &str) -> bool {
    let url = normalize(url);

    let Some((scheme, _)) = url.split_once(':') else {
        return true;
    };

    if !is_scheme(scheme) {
        return true;
    }

    if scheme == "data" {
        return IMAGE_TYPES
            .iter()
            .any(|kind| url.starts_with(&format!("data:image/{kind};")));
    }

    SCHEMES.contains(&scheme)
}

fn normalize(url: &str) -> String {
    url.trim_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect::<String>()
        .to_ascii_lowercase()
}

fn is_scheme(scheme: &str) -> bool {
    let mut chars = scheme.chars();

    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}
