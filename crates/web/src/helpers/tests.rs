use pretty_assertions::assert_eq;

use super::*;

fn shorts(links: &[PageLink]) -> Vec<&str> {
    links.iter().map(|l| l.short.unwrap_or(l.label.as_str())).collect()
}

#[test]
fn page_url_omits_first_page() {
    assert_eq!("/all", page_url("/all", &UrlFlags::default(), &[], 1));
    assert_eq!("/all?p=2", page_url("/all", &UrlFlags::default(), &[], 2));
    assert_eq!("/all?srt=yes", page_url("/all", &UrlFlags::default(), &[("srt", Some("yes"))], 1));
    assert_eq!("/all?srt=yes&p=3", page_url("/all", &UrlFlags::default(), &[("srt", Some("yes"))], 3));
}

#[test]
fn pagination_is_empty_for_single_page() {
    assert!(pagination(1, 1, "/all", &UrlFlags::default(), &[]).is_empty());
    assert!(pagination(1, 0, "/all", &UrlFlags::default(), &[]).is_empty());
}

#[test]
fn pagination_on_first_page() {
    let links = pagination(1, 3, "/all", &UrlFlags::default(), &[]);

    assert_eq!(vec!["«", "‹", "1", "2", "3", "›", "»"], shorts(&links));
    assert_eq!(None, links[0].url);
    assert_eq!(None, links[1].url);
    assert!(links[2].current);
    assert_eq!(Some("/all".to_owned()), links[2].url);
    assert_eq!(Some("/all?p=2".to_owned()), links[5].url);
    assert_eq!(Some("/all?p=3".to_owned()), links[6].url);
}

#[test]
fn pagination_on_last_page() {
    let links = pagination(3, 3, "/all", &UrlFlags::default(), &[]);

    assert_eq!(Some("/all?p=2".to_owned()), links[1].url);
    assert_eq!(None, links[5].url);
    assert_eq!(None, links[6].url);
}

#[test]
fn pagination_adds_gaps() {
    let links = pagination(10, 20, "/all", &UrlFlags::default(), &[]);

    assert_eq!(vec!["«", "‹", "…", "7", "8", "9", "10", "11", "12", "13", "…", "›", "»"], shorts(&links));
    assert_eq!(None, links[2].url);
    assert!(links[6].current);
}

#[test]
fn pagination_carries_flags_and_params() {
    let flags = UrlFlags {
        view_all: false,
        show_read: true,
    };
    let links = pagination(1, 2, "/all", &flags, &[("unread", Some("yes")), ("order", None)]);

    assert_eq!(Some("/all?srt=yes&unread=yes".to_owned()), links[2].url);
    assert_eq!(Some("/all?srt=yes&unread=yes&p=2".to_owned()), links[3].url);
}
