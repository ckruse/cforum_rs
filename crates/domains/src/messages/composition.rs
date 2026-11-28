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

use crate::settings::Options;

#[cfg(test)]
mod tests;

pub const STD_REPLACEMENT: &str = "alle";

pub fn compose(settings: &Options, name: Option<&str>, quoted: &str) -> String {
    let mut content = String::new();

    if let Some(greeting) = settings.greeting.as_deref() {
        content.push_str(&replace_names(greeting, name));
        content.push('\n');
    }

    content.push_str(quoted);

    if let Some(farewell) = settings.farewell.as_deref() {
        content.push_str("\n\n");
        content.push_str(farewell);
    }

    if let Some(signature) = settings.signature.as_deref() {
        content.push_str("\n-- \n");
        content.push_str(signature);
    }

    content
}

fn replace_names(greeting: &str, name: Option<&str>) -> String {
    let name = name.unwrap_or(STD_REPLACEMENT);
    let first_name = name.split_whitespace().next().unwrap_or(name);

    greeting.replace("{$name}", name).replace("{$vname}", first_name)
}

pub fn quote(settings: &Options, content: &str) -> String {
    let content = if settings.quote_signature == Some(true) {
        content
    } else {
        cf_markdown::split_signature(content).0
    };

    content
        .trim_end()
        .lines()
        .map(|line| {
            if line.is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
