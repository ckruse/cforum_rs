use super::*;

#[test]
fn test_fixed_policy_ignores_attempts() {
    let policy = RetryPolicy::from_mins(5);

    for attempts in [0, 1, 7, 99, i32::MAX] {
        assert_eq!(SignedDuration::from_secs(5 * 60), policy.delay(attempts));
    }
}

#[test]
fn test_fixed_mins_convert_to_secs() {
    assert_eq!(RetryPolicy::from_secs(300), RetryPolicy::from_mins(5));
}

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
