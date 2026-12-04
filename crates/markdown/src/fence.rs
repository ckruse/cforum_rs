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

static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:> *)*\s*(`{3,}|~{3,})").unwrap());

#[derive(Default)]
pub(crate) struct FenceTracker {
    open: Option<(u8, usize)>,
}

impl FenceTracker {
    pub(crate) fn feed(&mut self, line: &str) -> bool {
        let marker = FENCE
            .captures(line)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().bytes().next().map(|b| (b, m.len())));

        match (self.open, marker) {
            (Some((open_char, open_len)), Some((close_char, close_len)))
                if open_char == close_char && close_len >= open_len =>
            {
                self.open = None;
                true
            }

            (Some(_), _) => true,

            (None, Some(marker)) => {
                self.open = Some(marker);
                true
            }

            (None, None) => false,
        }
    }
}
