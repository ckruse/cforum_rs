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
