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

use cf_core::time;
use jiff::Timestamp;

use crate::slug::slugify;

#[cfg(test)]
mod tests;

const MAX_LENGTH: usize = 255;

pub fn thread_slug(now: Timestamp, subject: &str, attempt: u32) -> String {
    let name = slugify(subject).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let number = if attempt == 0 {
        String::new()
    } else {
        format!("{attempt}-")
    };

    format!("{}{number}{name}", date_prefix(now))
        .chars()
        .take(MAX_LENGTH)
        .collect()
}

fn date_prefix(now: Timestamp) -> String {
    now.to_zoned_datetime(time::forum_tz())
        .strftime("/%Y/%b/%d/")
        .to_string()
        .to_ascii_lowercase()
}
