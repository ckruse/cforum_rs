use pretty_assertions::assert_eq;

use super::xml_safe;

#[test]
fn xml_safe_keeps_valid_characters() {
    assert_eq!("Tab\tLF\nCR\r äöü € 🦄 👨‍👩‍👧‍👦", xml_safe("Tab\tLF\nCR\r äöü € 🦄 👨‍👩‍👧‍👦"));
}

#[test]
fn xml_safe_replaces_invalid_characters() {
    assert_eq!("a b c d e", xml_safe("a\u{0}b\u{1b}c\u{fffe}d\u{ffff}e"));
}
