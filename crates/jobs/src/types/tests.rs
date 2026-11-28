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

use super::*;

#[test]
fn test_back_off_backs_off_exponentially() {
    let policy = RetryPolicy::BackOff {
        base: SignedDuration::from_secs(10),
        max: SignedDuration::from_secs(60),
    };

    assert_eq!(SignedDuration::from_secs(10), policy.delay(0));
    assert_eq!(SignedDuration::from_secs(20), policy.delay(1));
    assert_eq!(SignedDuration::from_secs(40), policy.delay(2));
    assert_eq!(SignedDuration::from_secs(60), policy.delay(3));
    assert_eq!(SignedDuration::from_secs(60), policy.delay(4));
}

#[test]
fn back_off_saturates_at_max() {
    let policy = RetryPolicy::BackOff {
        base: SignedDuration::from_secs(10),
        max: SignedDuration::from_hours(1),
    };

    assert_eq!(SignedDuration::from_secs(10), policy.delay(-5));
    assert_eq!(SignedDuration::from_hours(1), policy.delay(i32::MAX));

    let overflowing = RetryPolicy::BackOff {
        base: SignedDuration::MAX,
        max: SignedDuration::from_hours(1),
    };

    assert_eq!(SignedDuration::from_hours(1), overflowing.delay(1));
}
