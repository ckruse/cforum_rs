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
