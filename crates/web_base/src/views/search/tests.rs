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

use cf_domains::search::finder::{START_SEL, STOP_SEL};

use super::{segments, truncate_words};

#[test]
fn splits_headlines_at_the_markers() {
    let headline = format!("<b>{START_SEL}html{STOP_SEL} & co");
    let segments = segments(&headline).expect("has a match");
    let parts = segments
        .iter()
        .map(|segment| (segment.text.as_str(), segment.mark))
        .collect::<Vec<_>>();

    assert_eq!(parts, [("<b>", false), ("html", true), (" & co", false)]);
    assert!(super::segments("no match").is_none());
}

#[test]
fn truncates_after_the_given_words() {
    assert_eq!(truncate_words("eins zwei  drei vier", 2), "eins zwei…");
    assert_eq!(truncate_words("eins zwei", 2), "eins zwei");
}
