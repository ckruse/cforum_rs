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
