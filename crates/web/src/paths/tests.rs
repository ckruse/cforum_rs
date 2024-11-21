use pretty_assertions::assert_eq;

use super::*;

fn all_flags() -> UrlFlags {
    UrlFlags {
        view_all: true,
        show_read: true,
    }
}

#[test]
fn without_flags_and_params_the_url_stays() {
    assert_eq!("/all", with_params("/all", &UrlFlags::default(), &[]));
    assert_eq!("/all/foo/1#m1", with_params("/all/foo/1#m1", &UrlFlags::default(), &[]));
}

#[test]
fn flags_come_first_in_a_fixed_order() {
    assert_eq!("/all?view_all=yes&srt=yes", with_params("/all", &all_flags(), &[]));
    assert_eq!("/all?view_all=yes&srt=yes&p=2", with_params("/all", &all_flags(), &[("p", Some("2"))]));
}

#[test]
fn params_replace_and_remove_flags() {
    assert_eq!("/all?view_all=yes&srt=no", with_params("/all", &all_flags(), &[("srt", Some("no"))]));
    assert_eq!("/all?view_all=yes", with_params("/all", &all_flags(), &[("srt", None)]));
    assert_eq!("/all", with_params("/all", &all_flags(), &[("srt", None), ("view_all", None), ("p", None)]));
}

#[test]
fn existing_query_and_fragment_are_kept() {
    let flags = UrlFlags {
        view_all: false,
        show_read: true,
    };

    assert_eq!("/all?unread=yes&srt=yes", with_params("/all?unread=yes", &flags, &[]));
    assert_eq!("/all/foo/42?srt=yes#m42", with_params("/all/foo/42#m42", &flags, &[]));
}

#[test]
fn values_are_encoded() {
    assert_eq!("/all?q=a+b%26c", with_params("/all", &UrlFlags::default(), &[("q", Some("a b&c"))]));
}
