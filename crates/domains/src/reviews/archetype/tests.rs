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

use super::{Archetype, Traits, archetype};

#[test]
fn first_matching_rule_wins() {
    let traits = Traits {
        messages: 40,
        answers: 30,
        accepted: 1,
        median_reply_seconds: Some(20 * 60),
        night_messages: 30,
        ..Traits::default()
    };

    assert_eq!(Archetype::FireBrigade, archetype(&traits));
    assert_eq!(
        Archetype::Regular,
        archetype(&Traits {
            messages: 40,
            ..Traits::default()
        })
    );
    assert_eq!(
        Archetype::Insider,
        archetype(&Traits {
            messages: 9,
            accepted: 9,
            ..Traits::default()
        })
    );
}
