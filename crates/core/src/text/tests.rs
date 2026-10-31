use std::borrow::Cow;

use pretty_assertions::assert_eq;

use super::normalize_newlines;

#[test]
fn converts_crlf_to_lf() {
    assert_eq!("a\nb\n", normalize_newlines("a\r\nb\r\n"));
}

#[test]
fn converts_lone_cr_to_lf() {
    assert_eq!("a\nb\n\nc", normalize_newlines("a\rb\r\n\rc"));
}

#[test]
fn borrows_values_without_cr() {
    assert!(matches!(normalize_newlines("a\nb"), Cow::Borrowed("a\nb")));
}
