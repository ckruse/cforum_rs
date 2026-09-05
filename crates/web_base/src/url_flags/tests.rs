use pretty_assertions::assert_eq;

use super::*;

#[test]
fn url_flags_take_srt_for_signed_in_users_only() {
    assert_eq!(UrlFlags::default(), url_flags(None, true, false));
    assert_eq!(UrlFlags::default(), url_flags(Some("srt=yes"), false, false));

    for query in ["srt=yes", "srt", "p=2&srt=no"] {
        let flags = url_flags(Some(query), true, false);

        assert!(flags.show_read, "{query}");
        assert!(!flags.view_all, "{query}");
    }
}

#[test]
fn url_flags_take_view_all_for_moderators_only() {
    assert_eq!(UrlFlags::default(), url_flags(Some("view_all=yes"), true, false));

    for query in ["view_all=yes", "view_all", "p=2&view_all=no"] {
        let flags = url_flags(Some(query), true, true);

        assert!(flags.view_all, "{query}");
        assert!(!flags.show_read, "{query}");
    }
}
