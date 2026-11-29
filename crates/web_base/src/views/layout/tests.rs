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

use cf_fixtures::OptionsBuilder;
use jiff::civil::date;
use pretty_assertions::assert_eq;

use super::*;

fn settings(notifications: bool, pms: bool, messages: bool) -> Options {
    OptionsBuilder::new()
        .show_unread_notifications_in_title(Some(notifications))
        .show_unread_pms_in_title(Some(pms))
        .show_new_messages_since_last_visit_in_title(Some(messages))
        .build()
}

fn counts() -> ContextCount {
    ContextCount {
        notifications: 1,
        mails: 2,
        cites: 0,
    }
}

#[test]
fn title_infos_joins_enabled_counters() {
    assert_eq!(title_infos(&settings(true, true, true), &counts(), 3), "(1/2/3) ");
    assert_eq!(title_infos(&settings(false, true, true), &counts(), 3), "(2/3) ");
    assert_eq!(title_infos(&settings(true, false, true), &counts(), 3), "(1/3) ");
}

#[test]
fn title_infos_is_empty_without_enabled_counters() {
    assert_eq!(title_infos(&settings(false, false, false), &counts(), 3), "");
}

#[test]
fn holiday_covers_blue_beanie_day_and_christmas_season() {
    assert_eq!(holiday(date(2026, 11, 29)), None);
    assert_eq!(holiday(date(2026, 11, 30)), Some(Holiday::BlueBeanie));
    assert_eq!(holiday(date(2026, 12, 1)), Some(Holiday::Christmas));
    assert_eq!(holiday(date(2027, 1, 5)), Some(Holiday::Christmas));
    assert_eq!(holiday(date(2027, 1, 6)), None);
}
