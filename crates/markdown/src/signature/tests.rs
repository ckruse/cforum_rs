use pretty_assertions::assert_eq;

use super::*;

#[test]
fn splits_off_the_last_signature() {
    assert_eq!(split("a\n\n-- \nsig\n"), ("a\n\n", Some("sig\n")));
    assert_eq!(split("-- \na\n\n-- \nsig\n"), ("-- \na\n\n", Some("sig\n")));
}

#[test]
fn needs_a_block_start() {
    assert_eq!(split("a\n-- \nsig\n"), ("a\n-- \nsig\n", None));
}

#[test]
fn ignores_signatures_in_code_blocks() {
    assert_eq!(split("~~~\n\n-- \nx\n~~~\n"), ("~~~\n\n-- \nx\n~~~\n", None));
}

#[test]
fn needs_the_last_marker() {
    assert_eq!(split("\n-- \na-- \n"), ("\n-- \na-- \n", None));
}

#[test]
fn escapes_block_starts_in_the_signature() {
    assert_eq!(inline_source("- a\n  # b\n\n1. c\n*d*\n"), "\\- a\n\\# b\n1\\. c\n*d*");
}
