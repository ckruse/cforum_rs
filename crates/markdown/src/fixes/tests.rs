use pretty_assertions::assert_eq;

use super::*;

#[test]
fn separates_quote_level_changes_by_blank_lines_at_the_lower_level() {
    assert_eq!(manual_fixes("a\n> b\n> > c\n> d\ne"), "a\n\n> b\n> \n> > c\n> \n> d\n\ne\n");
}

#[test]
fn treats_lines_of_only_non_breaking_spaces_as_blank_outside_code() {
    assert_eq!(manual_fixes("a\n\u{a0} \n> \u{a0}\nb"), "a\n\n\n>\n\nb\n");
    assert_eq!(manual_fixes("~~~\n\u{a0}\n~~~"), "~~~\n\u{a0}\n~~~\n");
    assert_eq!(manual_fixes("\u{a0}a"), "\u{a0}a\n");
}

#[test]
fn lowercases_fence_languages() {
    assert_eq!(manual_fixes("~~~ PHP\nX\n~~~"), "~~~ php\nX\n~~~\n");
}

#[test]
fn puts_a_blank_line_before_the_signature() {
    assert_eq!(manual_fixes("Gruß\n-- \nSig"), "Gruß\n\n-- \nSig\n");
}

#[test]
fn splits_lines_like_javascript() {
    assert_eq!(split_lines("a\r\nb\rc\n"), vec!["a", "b", "c", ""]);
}
