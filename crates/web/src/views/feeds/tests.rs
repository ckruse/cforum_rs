use jiff::civil::{DateTime, date};
use pretty_assertions::assert_eq;

use super::{to_chrono, to_rfc2822, xml_safe};

fn sample_date() -> DateTime {
    date(2024, 3, 10).at(12, 30, 0, 0)
}

#[test]
fn xml_safe_keeps_valid_characters() {
    assert_eq!("Tab\tLF\nCR\r äöü €", xml_safe("Tab\tLF\nCR\r äöü €"));
}

#[test]
fn xml_safe_replaces_invalid_characters() {
    assert_eq!("a b c d e", xml_safe("a\u{0}b\u{1b}c\u{fffe}d\u{ffff}e"));
}

#[test]
fn to_chrono_converts_as_utc() {
    assert_eq!("2024-03-10T12:30:00+00:00", to_chrono(sample_date()).unwrap().to_rfc3339());
}

#[test]
fn to_rfc2822_formats_as_utc() {
    assert_eq!("Sun, 10 Mar 2024 12:30:00 +0000", to_rfc2822(sample_date()).unwrap());
}
