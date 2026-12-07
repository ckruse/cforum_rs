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

use jiff::civil::date;
use pretty_assertions::assert_eq;

use super::*;

fn markdown() -> cf_markdown::Config {
    cf_markdown::Config {
        follow_allowlist: None,
        link_target_blank: false,
        base: url::Url::parse("http://localhost:4001/").unwrap(),
        html: false,
        header_start_index: 4,
    }
}

fn day(date: Date, subject: &str) -> Day {
    Day {
        id: 1,
        date: jiff_sqlx::Date::from(date),
        subject: subject.to_owned(),
        author: "Rolf".to_owned(),
        user_id: None,
        link: None,
        content: None,
    }
}

#[test]
fn days_after_today_are_upcoming_and_never_carry_content() {
    let days = [day(date(2026, 12, 1), "Erster"), day(date(2026, 12, 3), "Dritter")];
    let calendar = calendar(&markdown(), 2026, &days, date(2026, 12, 2));

    let kinds = calendar.iter().map(CalendarDay::css_class).collect::<Vec<_>>();
    let mut expected = vec!["open", "empty"];
    expected.resize(24, "upcoming");

    assert_eq!(expected, kinds);
}

#[test]
fn teaser_window_from_december_until_epiphany() {
    let current = TeaserWindow {
        year: 2026,
        from: date(2026, 12, 5),
        until: date(2026, 12, 5),
        day: Some(5),
    };
    assert_eq!(Some(current), teaser_window(date(2026, 12, 5)));

    let epiphany = TeaserWindow {
        year: 2026,
        from: date(2026, 12, 1),
        until: date(2026, 12, 24),
        day: None,
    };
    assert_eq!(Some(epiphany), teaser_window(date(2027, 1, 6)));

    assert_eq!(None, teaser_window(date(2026, 11, 30)));
    assert_eq!(None, teaser_window(date(2027, 1, 7)));
}
