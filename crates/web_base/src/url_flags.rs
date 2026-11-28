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

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UrlFlags {
    pub view_all: bool,
    pub show_read: bool,
}

impl UrlFlags {
    pub fn pairs(&self) -> Vec<(&'static str, &'static str)> {
        let mut pairs = Vec::with_capacity(2);

        if self.view_all {
            pairs.push(("view_all", "yes"));
        }

        if self.show_read {
            pairs.push(("srt", "yes"));
        }

        pairs
    }
}

pub fn url_flags(query: Option<&str>, signed_in: bool, may_view_all: bool) -> UrlFlags {
    let params = serde_urlencoded::from_str::<Vec<(String, String)>>(query.unwrap_or_default()).unwrap_or_default();

    UrlFlags {
        view_all: may_view_all && params.iter().any(|(name, _)| name == "view_all"),
        show_read: signed_in && params.iter().any(|(name, _)| name == "srt"),
    }
}
