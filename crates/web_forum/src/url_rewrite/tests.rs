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

use pretty_assertions::assert_eq;

use super::*;

#[test]
fn parses_years() {
    assert_eq!(Some(2004), parse_year("2004"));
    assert_eq!(Some(2004), parse_year("2004_1"));
    assert_eq!(None, parse_year("2004_"));
    assert_eq!(None, parse_year("2004_x"));
    assert_eq!(None, parse_year("abc"));
    assert_eq!(None, parse_year("+2004"));
    assert_eq!(None, parse_year(""));
}

#[test]
fn parses_months() {
    assert_eq!(Some(1), parse_month("1"));
    assert_eq!(Some(12), parse_month("12"));
    assert_eq!(None, parse_month("0"));
    assert_eq!(None, parse_month("13"));
    assert_eq!(None, parse_month("jan"));
}

#[test]
fn parses_tids() {
    assert_eq!(Some(123), parse_tid("t123"));
    assert_eq!(Some(123), parse_tid("t123.htm"));
    assert_eq!(Some(123), parse_tid("t123.html"));
    assert_eq!(Some(123), parse_tid("123"));
    assert_eq!(None, parse_tid("t"));
    assert_eq!(None, parse_tid("t12x"));
    assert_eq!(None, parse_tid("t123.php"));
}

fn thread(thread_id: i64, year: i16, month: i8) -> Thread {
    let created_at = jiff::civil::date(year, month, 1).at(12, 0, 0, 0).into();

    Thread {
        thread_id,
        forum_id: 1,
        tid: Some(123),
        message_id: thread_id,
        slug: format!("/{year}/{month}/1/thread-{thread_id}"),
        archived: true,
        deleted: false,
        sticky: false,
        flags: sqlx::types::Json(cf_domains::threads::Flags::default()),
        created_at,
        updated_at: created_at,
        latest_message: created_at,
        open_state: None,
        is_invisible: false,
        messages: vec![],
    }
}

fn ids(threads: &[Thread]) -> Vec<i64> {
    threads.iter().map(|t| t.thread_id).collect()
}

#[test]
fn narrow_keeps_threads_of_the_year() {
    let threads = vec![thread(1, 2003, 5), thread(2, 2004, 5), thread(3, 2004, 7)];

    assert_eq!(vec![2, 3], ids(&narrow(threads, 2004, None)));
}

#[test]
fn narrow_keeps_threads_of_the_month() {
    let threads = vec![thread(1, 2003, 5), thread(2, 2004, 5), thread(3, 2004, 7)];

    assert_eq!(vec![3], ids(&narrow(threads, 2004, Some(7))));
}

#[test]
fn narrow_falls_back_when_nothing_matches() {
    let threads = vec![thread(1, 2003, 5), thread(2, 2004, 5), thread(3, 2004, 7)];
    assert_eq!(vec![2, 3], ids(&narrow(threads, 2004, Some(9))));

    let threads = vec![thread(1, 2003, 5), thread(2, 2004, 5)];
    assert_eq!(vec![1, 2], ids(&narrow(threads, 2010, Some(5))));
}
