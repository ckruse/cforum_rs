use pretty_assertions::assert_eq;

use super::normalize_content;

#[test]
fn normalize_content_keeps_leading_indentation() {
    assert_eq!("    code", normalize_content("\n\n    code\n  "));
    assert_eq!("Text\nmehr", normalize_content("\r\nText\r\nmehr\r\n"));
}
