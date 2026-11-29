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

use cf_domains::accounts::ContextCount;
use cf_domains::settings::Options;
use jiff::civil::Date;

#[cfg(test)]
mod tests;

pub fn title_infos(settings: &Options, counts: &ContextCount, unread_messages: i64) -> String {
    let mut infos = String::new();

    if settings.show_unread_notifications_in_title == Some(true) {
        infos.push_str(&counts.notifications.to_string());
    }

    if settings.show_unread_pms_in_title == Some(true) {
        infos.push_str(&format!("/{}", counts.mails));
    }

    if settings.show_new_messages_since_last_visit_in_title == Some(true) {
        infos.push_str(&format!("/{unread_messages}"));
    }

    let infos = infos.trim_matches('/');

    if infos.is_empty() {
        String::new()
    } else {
        format!("({infos}) ")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holiday {
    Christmas,
    BlueBeanie,
}

pub fn holiday(date: Date) -> Option<Holiday> {
    match (date.month(), date.day()) {
        (12, _) | (1, 1..=5) => Some(Holiday::Christmas),
        (11, 30) => Some(Holiday::BlueBeanie),
        _ => None,
    }
}

pub fn forum_logo(holiday: Option<Holiday>) -> &'static str {
    match holiday {
        Some(Holiday::Christmas) => "/images/selfhtml-forum-weihnachtsmuetze.png",
        Some(Holiday::BlueBeanie) => "/images/selfhtml-forum-blue-beanie.svg",
        None => "/images/selfhtml-forum.svg",
    }
}

pub fn forum_logo_small(holiday: Option<Holiday>) -> &'static str {
    match holiday {
        Some(Holiday::Christmas) => "/images/selfhtml-forum-small-weihnachtsmuetze.png",
        Some(Holiday::BlueBeanie) | None => "/images/selfhtml-forum-small.svg",
    }
}

pub fn weblog_logo(holiday: Option<Holiday>) -> &'static str {
    match holiday {
        Some(Holiday::Christmas) => "/images/selfhtml-weblog-christmas.png",
        Some(Holiday::BlueBeanie) => "/images/selfhtml-weblog-blue-beanie.png",
        None => "/images/selfhtml-weblog.png",
    }
}
