use pretty_assertions::assert_eq;

use super::*;

#[test]
fn replaces_html_and_entities_without_html() {
    assert_eq!(protect("<b> &amp;", false), format!("{LT}b> {AMP}amp;"));
    assert_eq!(protect("<b> &amp;", true), "<b> &amp;");
}

#[test]
fn keeps_autolinks() {
    assert_eq!(protect("<https://a.de/> <a@b.de>", false), "<https://a.de/> <a@b.de>");
}

#[test]
fn keeps_escaped_characters() {
    assert_eq!(protect("\\< \\& \\~", false), "\\< \\& \\~");
}

#[test]
fn replaces_single_tildes() {
    assert_eq!(protect("~a~ ~~b~~ ~~~", false), format!("{TILDE}a{TILDE} ~~b~~ ~~~"));
}

#[test]
fn restores_the_markers() {
    assert_eq!(restore(&protect("<b> &amp; ~a~", false)), "<b> &amp; ~a~");
}
