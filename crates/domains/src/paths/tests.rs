/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

use cf_core::time;
use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use pretty_assertions::assert_eq;
use url::Url;

use super::*;
use crate::accounts::Author;
use crate::forums::ForumType;
use crate::groups::PermissionType;
use crate::messages::{Flags, MessageFormat};
use crate::threads;

fn config(base_url: &str) -> Config {
    Config {
        base_url: Url::parse(base_url).unwrap(),
        ..cf_fixtures::config()
    }
}

fn forum(slug: &str) -> Forum {
    let now = time::now_utc().to_sqlx();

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
        in_deletion: false,
        host: None,
    }
}

fn thread(slug: &str) -> Thread {
    let now = time::now_utc().to_sqlx();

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
        is_invisible: false,
        messages: vec![],
    }
}

fn message(message_id: i64, parent_id: Option<i64>) -> Message {
    let now = time::now_utc().to_sqlx();

    Message {
        message_id,
        thread_id: -1,
        forum_id: -1,
        parent_id,
        user_id: None,
        mid: None,
        upvotes: 0,
        downvotes: 0,
        draft: false,
        deleted: false,
        format: MessageFormat::Markdown,
        flags: sqlx::types::Json(Flags::default()),
        created_at: now,
        updated_at: now,
        author: "Author".to_owned(),
        uuid: None,
        ip: None,
        email: None,
        homepage: None,
        problematic_site: None,
        subject: "Subject".to_owned(),
        content: String::new(),
        editor_id: None,
        edit_author: None,
        thumbnail: None,
        thumbnail_alt: None,
        excerpt: None,
        is_read: false,
        is_subscribed: false,
        is_interesting: false,
        own_vote: None,
        user: None,
        tags: vec![],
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
        avatar_updated_at: avatar_updated_at.map(|ts| ts.to_zoned_datetime(TimeZone::UTC).datetime().to_sqlx()),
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
    assert_eq!(
        "https://host/forum/register/confirm?token=abc",
        confirm_registration_url(&config("https://host/forum/"), "abc")
    );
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
        Some("http://localhost:4001/assets/images/default_avatar/thumb/missing.png".to_owned()),
        avatar_url(&cf_fixtures::config(), Some(&author(1, None, Some(updated_at))))
    );
    assert_eq!(None, avatar_url(&cf_fixtures::config(), None::<&Author>));
}

#[test]
fn medium_avatar_url_uses_medium_style() {
    assert_eq!(
        Some("/uploads/users/avatars/000/000/001/medium/avatar.png".to_owned()),
        medium_avatar_url(&cf_fixtures::config(), Some(&author(1, Some("avatar.png"), None)))
    );
    assert_eq!(
        Some("http://localhost:4001/assets/images/default_avatar/medium/missing.png".to_owned()),
        medium_avatar_url(&cf_fixtures::config(), Some(&author(1, None, None)))
    );
}

#[test]
fn message_links_point_to_the_blog_for_blog_forums() {
    let config = config("https://forum.example/");
    let thread = thread("/2023/nov/05/artikel");
    let mut blog = forum("weblog");
    blog.r#type = ForumType::Blog;
    blog.host = Some("blog.example".to_owned());

    assert_eq!(
        "https://blog.example/2023/nov/05/artikel",
        message_link(&config, Some(&blog), &thread, &message(1, None))
    );
    assert_eq!(
        "https://blog.example/2023/nov/05/artikel#m2",
        message_link(&config, Some(&blog), &thread, &message(2, Some(1)))
    );
    assert_eq!(
        "https://forum.example/self/2023/nov/05/artikel/2#m2",
        message_link(&config, Some(&forum("self")), &thread, &message(2, Some(1)))
    );
}

fn static_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cf-assets-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    for sub in ["images", "css", "js", "media"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
        std::fs::write(dir.join(sub).join("icons.svg"), "hello").unwrap();
    }

    dir
}

fn asset_config(name: &str) -> Config {
    Config {
        static_dir: static_dir(name),
        ..config("https://forum.example/")
    }
}

#[test]
fn asset_url_appends_content_version() {
    assert_eq!(
        "https://forum.example/assets/images/icons.svg?v=2cf24dba5f",
        asset_url(&asset_config("version"), "/images/icons.svg")
    );
}

#[test]
fn asset_url_keeps_fragment_after_version() {
    assert_eq!(
        "https://forum.example/assets/images/icons.svg?v=2cf24dba5f#svg-help",
        asset_url(&asset_config("fragment"), "images/icons.svg#svg-help")
    );
}

#[test]
fn asset_url_without_version_for_unknown_files_and_directories() {
    let config = asset_config("unknown");

    assert_eq!("https://forum.example/assets/images/missing.svg#x", asset_url(&config, "images/missing.svg#x"));
    assert_eq!("https://forum.example/assets/images/", asset_url(&config, "images/"));
}

#[test]
fn asset_versions_skip_bundle_directories() {
    let versions = super::assets::scan(&static_dir("scan")).unwrap();

    assert_eq!(
        vec![("images/icons.svg".to_owned(), "2cf24dba5f".to_owned())],
        versions.into_iter().collect::<Vec<_>>()
    );
}

#[test]
fn asset_version_ignores_parent_segments() {
    let config = asset_config("parent");

    assert_eq!(None, asset_version(&config, "css/../images/icons.svg"));
    assert_eq!(Some("2cf24dba5f".to_owned()), asset_version(&config, "images/icons.svg"));
}

#[test]
fn parse_year_accepts_digits_only() {
    assert_eq!(Some(2005), parse_year("2005"));

    for invalid in ["", "20x5", "-1", "2005_1", "99999999999"] {
        assert_eq!(None, parse_year(invalid), "{invalid}");
    }
}

#[test]
fn parse_month_accepts_lowercase_names() {
    assert_eq!(Some(1), parse_month("jan"));
    assert_eq!(Some(12), parse_month("dec"));

    for invalid in ["", "01", "Jan", "foo", "january"] {
        assert_eq!(None, parse_month(invalid), "{invalid}");
    }
}
