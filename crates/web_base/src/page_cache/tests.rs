use pretty_assertions::assert_eq;

use super::*;

#[test]
fn classify_blog_paths() {
    let cases = [
        ("/", PageKind::BlogIndex),
        ("/feed/atom", PageKind::BlogFeed),
        ("/archive", PageKind::ArchiveYears),
        ("/tags/html", PageKind::Tag),
        ("/2024/nov", PageKind::BlogArchiveMonth),
        ("/2024/nov/05/slug", PageKind::BlogArticle),
        ("/new", PageKind::Other),
        ("/2024/nov/05/slug/edit", PageKind::Other),
    ];

    for (path, expected) in cases {
        assert_eq!(expected, PageKind::classify_blog(path), "{path}");
    }
}
