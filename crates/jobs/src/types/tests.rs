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
