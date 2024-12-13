use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use pretty_assertions::assert_eq;

use super::*;
use crate::accounts::Author;
use crate::forums::ForumType;
use crate::groups::PermissionType;
use crate::threads;

fn config(base_url: &str) -> Config {
    Config {
        base_url: base_url.to_owned(),
        ..cf_fixtures::config()
    }
}

fn forum(slug: &str) -> Forum {
    let now = Timestamp::now().to_zoned(TimeZone::UTC).datetime().to_sqlx();

    Forum {
        slug: slug.to_owned(),
        forum_id: -1,
        short_name: "short".to_owned(),
        name: "name".to_owned(),
        description: None,
        keywords: None,
        standard_permission: PermissionType::Write,
        position: 0,
        active: true,
        visible: true,
        r#type: ForumType::Forum,
        created_at: now,
        updated_at: now,
    }
}

fn thread(slug: &str) -> Thread {
    let now = Timestamp::now().to_zoned(TimeZone::UTC).datetime().to_sqlx();

    Thread {
        thread_id: -1,
        forum_id: -1,
        tid: None,
        message_id: -1,
        slug: slug.to_owned(),
        archived: false,
        deleted: false,
        sticky: false,
        flags: sqlx::types::Json(threads::Flags::default()),
        created_at: now,
        updated_at: now,
        latest_message: now,
        open_state: None,
        messages: vec![],
    }
}

fn author(user_id: i64, avatar_file_name: Option<&str>, avatar_updated_at: Option<Timestamp>) -> Author {
    Author {
        user_id,
        username: "author".to_owned(),
        admin: false,
        active: true,
        score: 0,
        avatar_file_name: avatar_file_name.map(str::to_owned),
        avatar_updated_at: avatar_updated_at.map(|ts| ts.to_zoned(TimeZone::UTC).datetime().to_sqlx()),
    }
}

#[test]
fn password_reset_mail_url_builds_confirm_link() {
    let cases = [
        ("http://localhost:4001", "http://localhost:4001/passwords/confirm?token=abc"),
        ("http://localhost:4001/", "http://localhost:4001/passwords/confirm?token=abc"),
        ("https://host/forum", "https://host/forum/passwords/confirm?token=abc"),
        ("https://host/forum/", "https://host/forum/passwords/confirm?token=abc"),
    ];

    for (base_url, expected) in cases {
        assert_eq!(expected, password_reset_mail_url(&config(base_url), "abc"), "{base_url}");
    }
}

#[test]
fn password_reset_mail_url_encodes_token() {
    assert_eq!(
        "http://localhost:4001/passwords/confirm?token=a%2Bb%2Fc%3D%26d",
        password_reset_mail_url(&config("http://localhost:4001"), "a+b/c=&d")
    );
}

#[test]
fn confirm_registration_url_builds_confirm_link() {
    let cases = [
        ("http://localhost:4001", "http://localhost:4001/register/confirm?token=abc"),
        ("http://localhost:4001/", "http://localhost:4001/register/confirm?token=abc"),
        ("https://host/forum", "https://host/forum/register/confirm?token=abc"),
        ("https://host/forum/", "https://host/forum/register/confirm?token=abc"),
    ];

    for (base_url, expected) in cases {
        assert_eq!(expected, confirm_registration_url(&config(base_url), "abc"), "{base_url}");
    }
}

#[test]
fn confirm_registration_url_encodes_token() {
    assert_eq!(
        "http://localhost:4001/register/confirm?token=a%2Bb%2Fc%3D%26d",
        confirm_registration_url(&config("http://localhost:4001"), "a+b/c=&d")
    );
}

#[test]
fn forum_urls_default_to_all() {
    let config = config("http://localhost:4001/");

    assert_eq!("http://localhost:4001/all", forum_url(&config, None));
    assert_eq!("http://localhost:4001/self", forum_url(&config, Some(&forum("self"))));
    assert_eq!("http://localhost:4001/self?unread=yes", forum_unread_url(&config, Some(&forum("self"))));
    assert_eq!("http://localhost:4001/all/unanswered", unanswered_url(&config, None));
}

#[test]
fn archive_urls() {
    let config = config("http://localhost:4001/");

    assert_eq!("http://localhost:4001/all/archive", archive_url(&config, None));
    assert_eq!("http://localhost:4001/self/archive", archive_url(&config, Some(&forum("self"))));
    assert_eq!("http://localhost:4001/all/2004", archive_year_url(&config, None, 2004));
    assert_eq!("http://localhost:4001/all/2004/jan", archive_month_url(&config, None, 2004, 1));
    assert_eq!("http://localhost:4001/self/2004/dec", archive_month_url(&config, Some(&forum("self")), 2004, 12));
}

#[test]
fn message_url_appends_message_id_and_anchor() {
    let config = config("https://host/forum");

    assert_eq!(
        "https://host/forum/self/2023/nov/02/foo",
        thread_url(&config, Some(&forum("self")), &thread("/2023/nov/02/foo"))
    );
    assert_eq!(
        "https://host/forum/self/2023/nov/02/foo/42#m42",
        message_url(&config, Some(&forum("self")), &thread("/2023/nov/02/foo"), 42)
    );
}

#[test]
fn action_urls() {
    let config = config("https://host/forum");

    assert_eq!(
        "https://host/forum/self/2023/nov/02/foo/close",
        thread_action_url(&config, Some(&forum("self")), &thread("/2023/nov/02/foo"), "close")
    );
    assert_eq!(
        "https://host/forum/all/2023/nov/02/foo/42/interesting",
        message_action_url(&config, None, &thread("/2023/nov/02/foo"), 42, "interesting")
    );
}

#[test]
fn avatar_url_partitions_user_id() {
    let config = Config {
        avatar_url: "/uploads/users/avatars/".to_owned(),
        ..cf_fixtures::config()
    };

    let updated_at = Timestamp::from_second(1_700_000_000).unwrap();

    assert_eq!(
        Some("/uploads/users/avatars/000/013/352/thumb/avatar.png?1700000000".to_owned()),
        avatar_url(&config, Some(&author(13352, Some("avatar.png"), Some(updated_at))))
    );
    assert_eq!(
        Some("/uploads/users/avatars/000/013/352/thumb/avatar.png".to_owned()),
        avatar_url(&config, Some(&author(13352, Some("avatar.png"), None)))
    );
}

#[test]
fn avatar_url_encodes_file_name() {
    assert_eq!(
        Some("/uploads/users/avatars/000/000/001/thumb/a%20b%23c%25d%C3%A4.png".to_owned()),
        avatar_url(&cf_fixtures::config(), Some(&author(1, Some("a b#c%dä.png"), None)))
    );
}

#[test]
fn avatar_url_without_file_or_user() {
    let updated_at = Timestamp::from_second(1_700_000_000).unwrap();

    assert_eq!(
        Some("/uploads/default_avatar/thumb/missing.png".to_owned()),
        avatar_url(&cf_fixtures::config(), Some(&author(1, None, Some(updated_at))))
    );
    assert_eq!(None, avatar_url(&cf_fixtures::config(), None::<&Author>));
}

#[test]
fn thread_feed_urls() {
    let config = config("http://localhost:4001/");
    let mut thread = thread("/2023/nov/02/foo");
    thread.thread_id = 42;

    assert_eq!("http://localhost:4001/self/feeds/atom/42", thread_atom_url(&config, Some(&forum("self")), &thread));
    assert_eq!("http://localhost:4001/all/feeds/rss/42", thread_rss_url(&config, None, &thread));
}

#[test]
fn personal_list_urls() {
    let config = config("http://localhost:4001/");

    assert_eq!("http://localhost:4001/all/stats", forum_stats_url(&config, None));
    assert_eq!("http://localhost:4001/self/stats", forum_stats_url(&config, Some(&forum("self"))));
    assert_eq!("http://localhost:4001/self/mark-all-read", mark_all_read_url(&config, Some(&forum("self"))));
    assert_eq!("http://localhost:4001/interesting", interesting_url(&config));
    assert_eq!("http://localhost:4001/subscriptions", subscriptions_url(&config));
    assert_eq!("http://localhost:4001/invisible", invisible_url(&config));
}
