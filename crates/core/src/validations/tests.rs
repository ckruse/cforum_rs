use pretty_assertions::assert_eq;

use super::*;

fn messages(errors: &FieldErrors, field: &str) -> Vec<String> {
    errors.get(field).into_iter().map(str::to_owned).collect()
}

#[test]
fn required_rejects_missing_value() {
    let mut errors = FieldErrors::new();
    required(&mut errors, "name", None, "fehlt");
    assert_eq!(messages(&errors, "name"), vec!["fehlt"]);
}

#[test]
fn required_rejects_empty_and_blank_values() {
    let mut errors = FieldErrors::new();
    required(&mut errors, "a", Some(""), "fehlt");
    required(&mut errors, "b", Some("   "), "fehlt");
    assert_eq!(messages(&errors, "a"), vec!["fehlt"]);
    assert_eq!(messages(&errors, "b"), vec!["fehlt"]);
}

#[test]
fn required_accepts_present_value() {
    let mut errors = FieldErrors::new();
    required(&mut errors, "name", Some("foo"), "fehlt");
    assert!(errors.is_empty());
}

#[test]
fn min_length_skips_missing_and_empty_values() {
    let mut errors = FieldErrors::new();
    min_length(&mut errors, "pw", None, 12, "zu kurz");
    min_length(&mut errors, "pw", Some(""), 12, "zu kurz");
    min_length(&mut errors, "pw", Some("  "), 12, "zu kurz");
    assert!(errors.is_empty());
}

#[test]
fn min_length_counts_chars_not_bytes() {
    let mut errors = FieldErrors::new();
    min_length(&mut errors, "pw", Some("äöü"), 3, "zu kurz");
    assert!(errors.is_empty());

    min_length(&mut errors, "pw", Some("äö"), 3, "zu kurz");
    assert_eq!(messages(&errors, "pw"), vec!["zu kurz"]);
}

#[test]
fn max_length_skips_missing_and_empty_values() {
    let mut errors = FieldErrors::new();
    max_length(&mut errors, "name", None, 2, "zu lang");
    max_length(&mut errors, "name", Some(""), 2, "zu lang");
    assert!(errors.is_empty());
}

#[test]
fn max_length_rejects_too_long_value() {
    let mut errors = FieldErrors::new();
    max_length(&mut errors, "name", Some("abc"), 3, "zu lang");
    assert!(errors.is_empty());

    max_length(&mut errors, "name", Some("abcd"), 3, "zu lang");
    assert_eq!(messages(&errors, "name"), vec!["zu lang"]);
}

#[test]
fn confirmation_skips_missing_value() {
    let mut errors = FieldErrors::new();
    confirmation(&mut errors, "pw_confirmation", None, None, "stimmt nicht");
    confirmation(&mut errors, "pw_confirmation", Some(""), Some("foo"), "stimmt nicht");
    assert!(errors.is_empty());
}

#[test]
fn confirmation_rejects_missing_confirmation() {
    let mut errors = FieldErrors::new();
    confirmation(&mut errors, "pw_confirmation", Some("geheim"), None, "stimmt nicht");
    confirmation(&mut errors, "pw_confirmation", Some("geheim"), Some(""), "stimmt nicht");
    assert_eq!(messages(&errors, "pw_confirmation"), vec!["stimmt nicht", "stimmt nicht"]);
}

#[test]
fn confirmation_rejects_mismatch() {
    let mut errors = FieldErrors::new();
    confirmation(&mut errors, "pw_confirmation", Some("geheim"), Some("geheim2"), "stimmt nicht");
    assert_eq!(messages(&errors, "pw_confirmation"), vec!["stimmt nicht"]);
}

#[test]
fn confirmation_accepts_match() {
    let mut errors = FieldErrors::new();
    confirmation(&mut errors, "pw_confirmation", Some("geheim"), Some("geheim"), "stimmt nicht");
    assert!(errors.is_empty());
}

#[test]
fn email_format_skips_missing_and_empty_values() {
    let mut errors = FieldErrors::new();
    email_format(&mut errors, "email", None, "ungültig");
    email_format(&mut errors, "email", Some(""), "ungültig");
    assert!(errors.is_empty());
}

#[test]
fn email_format_accepts_plausible_addresses() {
    let mut errors = FieldErrors::new();
    for email in ["foo@example.org", "foo.bar+baz@sub.example.de", "ä@bücher.de"] {
        email_format(&mut errors, "email", Some(email), "ungültig");
    }
    assert!(errors.is_empty());
}

#[test]
fn email_format_rejects_implausible_addresses() {
    for email in [
        "foo",
        "@example.org",
        "foo@",
        "foo@example",
        "foo@bar@example.org",
        "foo@.example.org",
        "foo bar@example.org",
    ] {
        let mut errors = FieldErrors::new();
        email_format(&mut errors, "email", Some(email), "ungültig");
        assert_eq!(messages(&errors, "email"), vec!["ungültig"], "{email}");
    }
}

#[test]
fn required_rejects_invisible_values() {
    let mut errors = FieldErrors::new();
    required(&mut errors, "a", Some("\u{200B}\u{200B}"), "fehlt");
    required(&mut errors, "b", Some("\u{FEFF} \u{2060}"), "fehlt");
    assert_eq!(messages(&errors, "a"), vec!["fehlt"]);
    assert_eq!(messages(&errors, "b"), vec!["fehlt"]);
}

#[test]
fn min_length_ignores_format_characters() {
    let mut errors = FieldErrors::new();
    min_length(&mut errors, "a", Some("ab\u{200B}\u{200B}"), 4, "zu kurz");
    min_length(&mut errors, "b", Some("ab c"), 3, "zu kurz");
    assert_eq!(messages(&errors, "a"), vec!["zu kurz"]);
    assert!(messages(&errors, "b").is_empty());
}

#[test]
fn max_length_counts_format_characters() {
    let mut errors = FieldErrors::new();
    max_length(&mut errors, "a", Some("abc\u{200B}"), 3, "zu lang");
    assert_eq!(messages(&errors, "a"), vec!["zu lang"]);
}
