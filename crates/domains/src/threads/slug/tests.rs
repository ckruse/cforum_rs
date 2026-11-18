use jiff::Timestamp;
use pretty_assertions::assert_eq;

use super::thread_slug;

fn noon() -> Timestamp {
    "2023-11-09T12:00:00Z".parse().unwrap()
}

#[test]
fn thread_slug_prefixes_date_without_leading_zero() {
    assert_eq!("/2023/nov/09/ein-test", thread_slug(noon(), "Ein Test", 0));
}

#[test]
fn thread_slug_numbers_collisions() {
    assert_eq!("/2023/nov/09/1-ein-test", thread_slug(noon(), "Ein Test", 1));
    assert_eq!("/2023/nov/09/2-ein-test", thread_slug(noon(), "Ein Test", 2));
}

#[test]
fn thread_slug_uses_berlin_date() {
    let late = "2023-11-09T23:30:00Z".parse().unwrap();

    assert_eq!("/2023/nov/10/ein-test", thread_slug(late, "Ein Test", 0));
}

#[test]
fn thread_slug_falls_back_to_uuid() {
    let slug = thread_slug(noon(), "?!", 0);
    let name = slug.strip_prefix("/2023/nov/09/").unwrap();

    assert!(uuid::Uuid::parse_str(name).is_ok(), "{slug}");
}

#[test]
fn thread_slug_is_truncated() {
    let slug = thread_slug(noon(), &"a".repeat(300), 0);

    assert_eq!(255, slug.chars().count());
}
