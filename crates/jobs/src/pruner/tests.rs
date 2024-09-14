use pretty_assertions::assert_eq;

use super::*;

type Fields = (Option<SignedDuration>, Option<SignedDuration>, i64, u32, std::time::Duration);

fn fields(config: &PruneConfig) -> Fields {
    (config.succeeded_after, config.failed_after, config.batch_size, config.max_batches, config.interval)
}

#[test]
fn normalized_clamps_invalid_values() {
    let valid = PruneConfig {
        succeeded_after: Some(MIN_RETENTION * 2),
        failed_after: None,
        batch_size: 10,
        max_batches: 3,
        interval: std::time::Duration::from_secs(5),
    };

    let invalid = PruneConfig {
        succeeded_after: Some(SignedDuration::from_secs(1)),
        failed_after: Some(SignedDuration::ZERO),
        batch_size: 0,
        max_batches: 0,
        interval: std::time::Duration::ZERO,
    };

    let cases = [
        (&valid, fields(&valid)),
        (&invalid, (Some(MIN_RETENTION), Some(MIN_RETENTION), DEFAULT_BATCH_SIZE, 1, DEFAULT_INTERVAL)),
    ];

    for (config, expected) in cases {
        assert_eq!(expected, fields(&config.normalized()));
    }
}
