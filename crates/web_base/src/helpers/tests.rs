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

use jiff::tz::TimeZone;
use pretty_assertions::assert_eq;

use super::*;

fn shorts(links: &[PageLink]) -> Vec<&str> {
    links.iter().map(|l| l.short.unwrap_or(l.label.as_str())).collect()
}

#[test]
fn pagination_is_empty_for_single_page() {
    assert!(pagination(1, 1, "/all", &UrlFlags::default(), &[]).is_empty());
    assert!(pagination(1, 0, "/all", &UrlFlags::default(), &[]).is_empty());
}

#[test]
fn pagination_on_first_page() {
    let links = pagination(1, 3, "/all", &UrlFlags::default(), &[]);

    assert_eq!(vec!["«", "‹", "1", "2", "3", "›", "»"], shorts(&links));
    assert_eq!(None, links[0].url);
    assert_eq!(None, links[1].url);
    assert!(links[2].current);
    assert_eq!(Some("/all".to_owned()), links[2].url);
    assert_eq!(Some("/all?p=2".to_owned()), links[5].url);
    assert_eq!(Some("/all?p=3".to_owned()), links[6].url);
}

#[test]
fn pagination_on_last_page() {
    let links = pagination(3, 3, "/all", &UrlFlags::default(), &[]);

    assert_eq!(Some("/all?p=2".to_owned()), links[1].url);
    assert_eq!(None, links[5].url);
    assert_eq!(None, links[6].url);
}

#[test]
fn pagination_adds_gaps() {
    let links = pagination(10, 20, "/all", &UrlFlags::default(), &[]);

    assert_eq!(vec!["«", "‹", "…", "7", "8", "9", "10", "11", "12", "13", "…", "›", "»"], shorts(&links));
    assert_eq!(None, links[2].url);
    assert!(links[6].current);
}

#[test]
fn pagination_carries_flags_and_params() {
    let flags = UrlFlags {
        view_all: false,
        show_read: true,
    };
    let links = pagination(1, 2, "/all", &flags, &[("unread", Some("yes")), ("order", None)]);

    assert_eq!(Some("/all?srt=yes&unread=yes".to_owned()), links[2].url);
    assert_eq!(Some("/all?srt=yes&unread=yes&p=2".to_owned()), links[3].url);
}

#[test]
fn page_suffix_names_pages_after_the_first() {
    assert_eq!("", page_suffix(&pagination(1, 3, "/all", &UrlFlags::default(), &[])));
    assert_eq!(" – Seite 2", page_suffix(&pagination(2, 3, "/all", &UrlFlags::default(), &[])));
}

#[test]
fn format_date_falls_back_on_missing_format() {
    let value = jiff::civil::date(2026, 1, 1).at(12, 30, 0, 0).into();

    assert_eq!("01.01.2026 13:30", format_date(&value, None));
    assert_eq!("01.01.2026 13:30", format_date(&value, Some("")));
}

fn utc_timestamp(day: i8, hour: i8, minute: i8) -> Timestamp {
    jiff::civil::date(2026, 1, day)
        .at(hour, minute, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .map(|zoned| zoned.timestamp())
        .unwrap_or_default()
}

#[test]
fn format_posting_date_uses_short_format_for_today() {
    let value = jiff::civil::date(2026, 1, 10).at(8, 0, 0, 0).into();

    assert_eq!("09:00", format_posting_date(&value, Some("%d.%m.%Y %H:%M"), utc_timestamp(10, 15, 0)));
}

#[test]
fn format_posting_date_uses_full_format_for_yesterday_within_24_hours() {
    let value = jiff::civil::date(2026, 1, 9).at(19, 0, 0, 0).into();

    assert_eq!("09.01.2026 20:00", format_posting_date(&value, Some("%d.%m.%Y %H:%M"), utc_timestamp(10, 9, 0)));
}

#[test]
fn format_posting_date_compares_days_in_local_time() {
    let value = jiff::civil::date(2026, 1, 9).at(22, 30, 0, 0).into();

    assert_eq!("09.01.2026 23:30", format_posting_date(&value, Some("%d.%m.%Y %H:%M"), utc_timestamp(9, 23, 30)));
}

#[test]
fn web_url_accepts_only_http_urls() {
    assert_eq!(Some("https://example.org/"), web_url(" https://example.org/ "));
    assert_eq!(Some("HTTP://example.org/"), web_url("HTTP://example.org/"));
    assert_eq!(None, web_url("javascript:alert(1)"));
    assert_eq!(None, web_url("example.org"));
    assert_eq!(None, web_url(""));
}

#[test]
fn byte_size_uses_binary_units_and_decimal_comma() {
    assert_eq!("512\u{202F}B", byte_size(512));
    assert_eq!("1,5\u{202F}kB", byte_size(1536));
    assert_eq!("8,4\u{202F}GB", byte_size(8_971_024_063));
}

#[test]
fn percent_formats_ratios() {
    assert_eq!("12,3\u{202F}%", percent(0.1234));
}

#[test]
fn milliseconds_picks_a_readable_unit() {
    assert_eq!("0,42\u{202F}ms", milliseconds(0.42));
    assert_eq!("1,3\u{202F}s", milliseconds(1300.0));
    assert_eq!("6,0\u{202F}min", milliseconds(360_000.0));
}
