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

use jiff::civil::{self, Date, Time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use jiff_sqlx::DateTime;

pub fn forum_tz() -> TimeZone {
    TimeZone::get("Europe/Berlin").unwrap_or(TimeZone::UTC)
}

pub fn now_utc() -> civil::DateTime {
    Timestamp::now().to_zoned_datetime(TimeZone::UTC).datetime()
}

pub fn today() -> Date {
    ZonedDateTime::now().with_time_zone(forum_tz()).date()
}

pub fn utc_midnight(date: Date) -> DateTime {
    date.to_zoned_datetime(forum_tz())
        .map(|zoned| zoned.with_time_zone(TimeZone::UTC).datetime())
        .unwrap_or_else(|_| date.to_datetime(Time::midnight()))
        .into()
}

pub fn utc(value: &DateTime) -> ZonedDateTime {
    value
        .to_jiff()
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap_or_else(|_| Timestamp::UNIX_EPOCH.to_zoned_datetime(TimeZone::UTC))
}

pub fn local(value: &DateTime) -> ZonedDateTime {
    utc(value).with_time_zone(forum_tz())
}
