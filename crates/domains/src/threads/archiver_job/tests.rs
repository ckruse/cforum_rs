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

use super::*;

fn now() -> civil::DateTime {
    date(2025, 11, 26).at(12, 0, 0, 0)
}

fn locked(days_old: i64) -> Locked {
    Locked {
        archived: false,
        sticky: false,
        deleted: true,
        no_archive: true,
        latest_message: now() - SignedDuration::from_hours(days_old * 24),
    }
}

#[test]
fn archived_or_sticky_threads_are_never_touched() {
    let criteria = [
        Criterion::Deleted { days: 1 },
        Criterion::NoArchive { days: 1 },
        Criterion::TooManyMessages,
        Criterion::ForumLimit,
    ];

    for criterion in criteria {
        let sticky = Locked {
            sticky: true,
            ..locked(10)
        };
        let archived = Locked {
            archived: true,
            ..locked(10)
        };

        assert!(still_applies(criterion, locked(10), now()), "{criterion:?}");
        assert!(!still_applies(criterion, sticky, now()), "{criterion:?}");
        assert!(!still_applies(criterion, archived, now()), "{criterion:?}");
    }
}

#[test]
fn deleted_criterion_requires_deleted_and_old_threads() {
    let criterion = Criterion::Deleted { days: 5 };
    let restored = Locked {
        deleted: false,
        ..locked(10)
    };

    assert!(!still_applies(criterion, restored, now()));
    assert!(!still_applies(criterion, locked(2), now()));
}

#[test]
fn no_archive_criterion_requires_flag_and_old_threads() {
    let criterion = Criterion::NoArchive { days: 5 };
    let unflagged = Locked {
        no_archive: false,
        ..locked(10)
    };

    assert!(!still_applies(criterion, unflagged, now()));
    assert!(!still_applies(criterion, locked(2), now()));
}
