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

pub struct ThreadFeeds {
    pub atom_url: String,
    pub rss_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogoImage {
    pub src: &'static str,
    pub width: u16,
    pub height: u16,
}

pub fn holiday(date: Date) -> Option<Holiday> {
    match (date.month(), date.day()) {
        (12, _) | (1, 1..=5) => Some(Holiday::Christmas),
        (11, 30) => Some(Holiday::BlueBeanie),
        _ => None,
    }
}

pub fn forum_logo(holiday: Option<Holiday>) -> LogoImage {
    let src = match holiday {
        Some(Holiday::Christmas) => "images/selfhtml-forum-christmas.svg",
        Some(Holiday::BlueBeanie) => "images/selfhtml-forum-blue-beanie.svg",
        None => "images/selfhtml-forum.svg",
    };

    LogoImage {
        src,
        width: 160,
        height: 178,
    }
}

pub fn forum_logo_small(holiday: Option<Holiday>) -> LogoImage {
    match holiday {
        Some(Holiday::Christmas) => LogoImage {
            src: "images/selfhtml-forum-small-christmas.svg",
            width: 177,
            height: 61,
        },
        Some(Holiday::BlueBeanie) => LogoImage {
            src: "images/selfhtml-forum-small-blue-beanie.svg",
            width: 162,
            height: 59,
        },
        None => LogoImage {
            src: "images/selfhtml-forum-small.svg",
            width: 156,
            height: 48,
        },
    }
}

pub fn weblog_logo(holiday: Option<Holiday>) -> LogoImage {
    match holiday {
        Some(Holiday::Christmas) => LogoImage {
            src: "images/selfhtml-weblog-christmas.svg",
            width: 390,
            height: 73,
        },
        Some(Holiday::BlueBeanie) => LogoImage {
            src: "images/selfhtml-weblog-blue-beanie.svg",
            width: 368,
            height: 70,
        },
        None => LogoImage {
            src: "images/selfhtml-weblog.svg",
            width: 362,
            height: 58,
        },
    }
}
