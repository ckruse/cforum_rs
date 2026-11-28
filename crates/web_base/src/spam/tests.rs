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

use jiff::{SignedDuration, Timestamp};
use pretty_assertions::assert_eq;

use super::*;

fn now() -> Timestamp {
    Timestamp::from_second(1_800_000_000).unwrap()
}

fn started_ago(secs: i64) -> Option<Timestamp> {
    Some(now() - SignedDuration::from_secs(secs))
}

#[test]
fn missing_cookie_is_rejected() {
    assert_eq!(FormCheck::Rejected("no_form_cookie"), REGISTRATION.classify(None, now()));
}

#[test]
fn timestamp_in_the_future_is_rejected() {
    assert_eq!(FormCheck::Rejected("too_fast"), REGISTRATION.classify(started_ago(-60), now()));
}

#[test]
fn registration_window() {
    let cases = [
        (2, FormCheck::Rejected("too_fast")),
        (3, FormCheck::Valid),
        (4 * 60 * 60, FormCheck::Valid),
        (4 * 60 * 60 + 1, FormCheck::Expired),
    ];

    for (age, expected) in cases {
        assert_eq!(expected, REGISTRATION.classify(started_ago(age), now()), "age {age}s");
    }
}
