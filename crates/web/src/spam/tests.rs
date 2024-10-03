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
