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

use cf_core::{CoreError, time};
use cf_markdown::CodeBlock;
use jiff::ToSpan;
use jiff::civil::Date;
use jiff_sqlx::DateTime;
use url::Url;

use crate::AppState;
use crate::abilities::session_access_forum;
use crate::forums::oldest_forum_created;
use crate::groups::AccessLevel;

pub mod archetype;
pub mod code;
pub mod forum;
mod notification_job;
mod refresh_job;
pub mod store;
pub mod user;

pub use notification_job::{ReviewNotificationJob, notify_users};
pub use refresh_job::ReviewRefreshJob;

#[cfg(test)]
mod tests;

const TEASER_UNTIL_JANUARY: i8 = 6;

pub fn year_bounds(year: i16) -> Option<(DateTime, DateTime)> {
    let start = Date::new(year, 1, 1).ok()?;
    let end = start.checked_add(1.year()).ok()?;

    Some((time::utc_midnight(start), time::utc_midnight(end)))
}

pub fn public_forum_ids(state: &AppState) -> Vec<i64> {
    state
        .forums()
        .iter()
        .filter(|forum| session_access_forum(None, forum, AccessLevel::Read))
        .map(|forum| forum.forum_id)
        .collect()
}

pub async fn first_year(state: &AppState) -> Result<Option<i16>, CoreError> {
    let oldest = oldest_forum_created(&public_forum_ids(state), &state.pool).await?;

    Ok(oldest.map(|created| time::local(&created).year()))
}

pub fn latest_year(today: Date) -> i16 {
    if is_new_years_eve(today) {
        today.year()
    } else {
        today.year() - 1
    }
}

pub fn available(year: i16, first_year: i16, today: Date) -> bool {
    year >= first_year && year <= latest_year(today)
}

pub fn teaser_year(today: Date) -> Option<i16> {
    if is_new_years_eve(today) {
        return Some(today.year());
    }

    (today.month() == 1 && today.day() <= TEASER_UNTIL_JANUARY).then(|| today.year() - 1)
}

fn is_new_years_eve(today: Date) -> bool {
    today.month() == 12 && today.day() == 31
}

pub(crate) fn code_blocks(content: &str, format: &str, base: &Url) -> Vec<CodeBlock> {
    match format {
        "cforum" if content.contains("[code") => {
            cf_markdown::code_blocks(&cf_markdown::legacy::to_markdown(content, base))
        }
        "markdown" | "markdown-blog" if content.contains("```") || content.contains("~~~") => {
            cf_markdown::code_blocks(content)
        }
        _ => Vec::new(),
    }
}
