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

use std::str::FromStr;

use atom_syndication::Feed;
use axum::http::{StatusCode, header};
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_domains::messages::Flags;
use cf_domains::paths;
use cf_domains::threads::Thread;
use cf_fixtures::{ForumBuilder, MessageBuilder, ThreadBuilder};
use jiff::civil::date;
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use rss::Channel;
use sqlx::PgPool;

use super::App;

const BASE: &str = "http://localhost:4001";
const ATOM: &str = "application/atom+xml; charset=utf-8";
const RSS: &str = "application/rss+xml; charset=utf-8";

fn utc(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> DateTime {
    date(year, month, day).at(hour, minute, 0, 0).into()
}

async fn public_forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(PermissionType::Read)
        .create(pool)
        .await
}

async fn private_forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(PermissionType::Private)
        .create(pool)
        .await
}

async fn thread_at(pool: &PgPool, forum: &Forum, slug: &str, subject: &str, created_at: DateTime) -> Thread {
    ThreadBuilder::new()
        .forum(forum)
        .slug(slug)
        .created_at(created_at)
        .message(MessageBuilder::new().subject(subject).content("Hallo **Welt**"))
        .create(pool)
        .await
}

fn deleted_flags() -> Flags {
    Flags {
        reason: Some("spam".to_owned()),
        mentions: Vec::new(),
        no_answer_admin: None,
        no_answer: false,
        accepted: false,
        flagged: None,
        flagged_dup_url: None,
        custom_reason: None,
    }
}

async fn get(app: &App, path: &str) -> (StatusCode, Option<String>, String) {
    let response = cf_fixtures::get(path).send(&app.router).await;
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    (status, content_type, super::body_text(response).await)
}

async fn get_atom(app: &App, path: &str) -> Feed {
    let (status, content_type, body) = get(app, path).await;
    assert_eq!(StatusCode::OK, status);
    assert_eq!(Some(ATOM), content_type.as_deref());

    Feed::from_str(&body).unwrap()
}

async fn get_rss(app: &App, path: &str) -> Channel {
    let (status, content_type, body) = get(app, path).await;
    assert_eq!(StatusCode::OK, status);
    assert_eq!(Some(RSS), content_type.as_deref());

    Channel::from_str(&body).unwrap()
}

fn message_url(forum: &Forum, thread: &Thread, message_id: i64) -> String {
    paths::message_url(&cf_fixtures::config(), Some(forum), thread, message_id)
}

fn link_href<'a>(feed: &'a Feed, rel: &str) -> Option<&'a str> {
    feed.links().iter().find(|l| l.rel() == rel).map(|l| l.href())
}

fn entry_titles(feed: &Feed) -> Vec<&str> {
    feed.entries().iter().map(|e| e.title().value.as_str()).collect()
}

fn item_titles(channel: &Channel) -> Vec<&str> {
    channel.items().iter().filter_map(|i| i.title()).collect()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn atom_index_lists_threads(pool: PgPool) {
    let forum = public_forum(&pool, "feeds").await;
    let older = thread_at(&pool, &forum, "/2024/mar/10/aelter", "Älter", utc(2024, 3, 10, 12, 0)).await;
    let newer = thread_at(&pool, &forum, "/2024/mar/11/neuer", "Neuer", utc(2024, 3, 11, 12, 0)).await;
    let app = App::new(pool).await;

    let feed = get_atom(&app, "/all/feeds/atom").await;

    assert_eq!("alle Foren", feed.title().value);
    assert_eq!(Some(format!("{BASE}/all/feeds/atom").as_str()), link_href(&feed, "self"));
    assert_eq!(Some(format!("{BASE}/all").as_str()), link_href(&feed, "alternate"));
    assert_eq!(vec!["Neuer", "Älter"], entry_titles(&feed));

    let entry = &feed.entries()[1];
    assert_eq!(paths::thread_url(&cf_fixtures::config(), Some(&forum), &older), entry.id());
    assert_eq!(message_url(&forum, &older, older.message_id), entry.links()[0].href());
    assert_eq!("2024-03-10T12:00:00+00:00", entry.published().unwrap().to_rfc3339());
    assert!(
        entry
            .content()
            .and_then(|c| c.value())
            .unwrap()
            .contains("<strong>Welt</strong>")
    );
    assert!(entry.authors()[0].name().starts_with("Author "));
    assert_eq!(None, entry.authors()[0].email());

    assert_eq!(paths::thread_url(&cf_fixtures::config(), Some(&forum), &newer), feed.entries()[0].id());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn atom_index_includes_author_email_and_homepage(pool: PgPool) {
    let forum = public_forum(&pool, "feeds").await;
    ThreadBuilder::new()
        .forum(&forum)
        .message(
            MessageBuilder::new()
                .author("Rudi")
                .email("rudi@example.org")
                .homepage("https://example.org/rudi"),
        )
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let feed = get_atom(&app, "/all/feeds/atom").await;
    let author = &feed.entries()[0].authors()[0];

    assert_eq!("Rudi", author.name());
    assert_eq!(Some("rudi@example.org"), author.email());
    assert_eq!(Some("https://example.org/rudi"), author.uri());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_feed_is_restricted_to_forum(pool: PgPool) {
    let forum = public_forum(&pool, "feeds").await;
    let other = public_forum(&pool, "andere").await;
    thread_at(&pool, &forum, "/2024/mar/10/hier", "Hier", utc(2024, 3, 10, 12, 0)).await;
    thread_at(&pool, &other, "/2024/mar/10/dort", "Dort", utc(2024, 3, 10, 12, 0)).await;
    let app = App::new(pool).await;

    let feed = get_atom(&app, "/feeds/feeds/atom").await;

    assert_eq!("Forum feeds", feed.title().value);
    assert_eq!(Some(format!("{BASE}/feeds/feeds/atom").as_str()), link_href(&feed, "self"));
    assert_eq!(vec!["Hier"], entry_titles(&feed));

    let channel = get_rss(&app, "/feeds/feeds/rss").await;

    assert_eq!("Forum feeds", channel.title());
    assert_eq!(vec!["Hier"], item_titles(&channel));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_feeds_hide_deleted_and_archived_threads(pool: PgPool) {
    let forum = public_forum(&pool, "feeds").await;
    thread_at(&pool, &forum, "/2024/mar/10/sichtbar", "Sichtbar", utc(2024, 3, 10, 12, 0)).await;
    ThreadBuilder::new()
        .forum(&forum)
        .message(
            MessageBuilder::new()
                .subject("Gelöscht")
                .deleted(true)
                .flags(deleted_flags()),
        )
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&forum)
        .archived(true)
        .message(MessageBuilder::new().subject("Archiviert"))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let feed = get_atom(&app, "/all/feeds/atom").await;
    assert_eq!(vec!["Sichtbar"], entry_titles(&feed));

    let channel = get_rss(&app, "/all/feeds/rss").await;
    assert_eq!(vec!["Sichtbar"], item_titles(&channel));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_feeds_hide_private_forums(pool: PgPool) {
    let forum = public_forum(&pool, "feeds").await;
    let private = private_forum(&pool, "intern").await;
    thread_at(&pool, &forum, "/2024/mar/10/offen", "Offen", utc(2024, 3, 10, 12, 0)).await;
    thread_at(&pool, &private, "/2024/mar/10/geheim", "Geheim", utc(2024, 3, 10, 12, 0)).await;
    let app = App::new(pool).await;

    let feed = get_atom(&app, "/all/feeds/atom").await;
    assert_eq!(vec!["Offen"], entry_titles(&feed));

    let channel = get_rss(&app, "/all/feeds/rss").await;
    assert_eq!(vec!["Offen"], item_titles(&channel));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn rss_index_lists_threads(pool: PgPool) {
    let forum = public_forum(&pool, "feeds").await;
    let thread = thread_at(&pool, &forum, "/2024/mar/10/rss", "RSS-Thread", utc(2024, 3, 10, 12, 30)).await;
    let app = App::new(pool).await;

    let channel = get_rss(&app, "/all/feeds/rss").await;

    assert_eq!("alle Foren", channel.title());
    assert_eq!(format!("{BASE}/all"), channel.link());
    assert_eq!("Forum als Ergänzung zum SELFHTML-Wiki und zur Dokumentation SELFHTML", channel.description());

    let self_link = &channel.atom_ext().unwrap().links()[0];
    assert_eq!("self", self_link.rel());
    assert_eq!(format!("{BASE}/all/feeds/rss"), self_link.href());

    let url = message_url(&forum, &thread, thread.message_id);
    let item = &channel.items()[0];
    assert_eq!(Some("RSS-Thread"), item.title());
    assert_eq!(Some(url.as_str()), item.link());
    assert_eq!(Some(url.as_str()), item.guid().map(|g| g.value()));
    assert_eq!(Some("Sun, 10 Mar 2024 12:30:00 +0000"), item.pub_date());
    assert!(item.description().unwrap().contains("<strong>Welt</strong>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn atom_thread_feed_lists_messages(pool: PgPool) {
    let forum = public_forum(&pool, "feeds").await;
    let thread = thread_at(&pool, &forum, "/2024/mar/10/baum", "Wurzel", utc(2024, 3, 10, 12, 0)).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .subject("Antwort")
        .created_at(utc(2024, 3, 10, 13, 0))
        .create(&pool)
        .await;
    let sub = MessageBuilder::new()
        .parent(&answer)
        .subject("Unterantwort")
        .created_at(utc(2024, 3, 10, 14, 0))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let feed = get_atom(&app, &format!("/all/feeds/atom/{}", thread.thread_id)).await;

    assert_eq!("Wurzel – alle Foren", feed.title().value);
    assert_eq!(Some(format!("{BASE}/all/feeds/atom/{}", thread.thread_id).as_str()), link_href(&feed, "self"));
    assert_eq!(Some(message_url(&forum, &thread, thread.message_id).as_str()), link_href(&feed, "alternate"));
    assert_eq!(vec!["Wurzel", "Antwort", "Unterantwort"], entry_titles(&feed));

    let ids = feed.entries().iter().map(|e| e.id()).collect::<Vec<_>>();
    assert_eq!(
        vec![
            message_url(&forum, &thread, thread.message_id),
            message_url(&forum, &thread, answer.message_id),
            message_url(&forum, &thread, sub.message_id),
        ],
        ids
    );
    assert_eq!("2024-03-10T13:00:00+00:00", feed.entries()[1].published().unwrap().to_rfc3339());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn rss_thread_feed_lists_messages(pool: PgPool) {
    let forum = public_forum(&pool, "feeds").await;
    let thread = thread_at(&pool, &forum, "/2024/mar/10/baum", "Wurzel", utc(2024, 3, 10, 12, 0)).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .subject("Antwort")
        .created_at(utc(2024, 3, 10, 13, 0))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let channel = get_rss(&app, &format!("/all/feeds/rss/{}", thread.thread_id)).await;

    assert_eq!("Wurzel – alle Foren", channel.title());
    assert_eq!(format!("{BASE}/all/feeds/rss/{}", thread.thread_id), channel.atom_ext().unwrap().links()[0].href());
    assert_eq!(vec!["Wurzel", "Antwort"], item_titles(&channel));

    let url = message_url(&forum, &thread, answer.message_id);
    let item = &channel.items()[1];
    assert_eq!(Some(url.as_str()), item.link());
    assert_eq!(Some(url.as_str()), item.guid().map(|g| g.value()));
    assert_eq!(Some("Sun, 10 Mar 2024 13:00:00 +0000"), item.pub_date());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn thread_feeds_hide_deleted_answers(pool: PgPool) {
    let forum = public_forum(&pool, "feeds").await;
    let thread = thread_at(&pool, &forum, "/2024/mar/10/baum", "Wurzel", utc(2024, 3, 10, 12, 0)).await;
    MessageBuilder::new()
        .thread(&thread)
        .subject("Gelöscht")
        .deleted(true)
        .flags(deleted_flags())
        .created_at(utc(2024, 3, 10, 13, 0))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let feed = get_atom(&app, &format!("/all/feeds/atom/{}", thread.thread_id)).await;
    assert_eq!(vec!["Wurzel"], entry_titles(&feed));

    let channel = get_rss(&app, &format!("/all/feeds/rss/{}", thread.thread_id)).await;
    assert_eq!(vec!["Wurzel"], item_titles(&channel));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn thread_feeds_of_unknown_or_deleted_threads_are_not_found(pool: PgPool) {
    let forum = public_forum(&pool, "feeds").await;
    let private = private_forum(&pool, "intern").await;
    let deleted = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().deleted(true).flags(deleted_flags()))
        .create(&pool)
        .await;
    let hidden = thread_at(&pool, &private, "/2024/mar/10/geheim", "Geheim", utc(2024, 3, 10, 12, 0)).await;
    let app = App::new(pool).await;

    for thread_id in [0, deleted.thread_id, hidden.thread_id] {
        for kind in ["atom", "rss"] {
            let (status, _, _) = get(&app, &format!("/all/feeds/{kind}/{thread_id}")).await;
            assert_eq!(StatusCode::NOT_FOUND, status, "{kind} feed of thread {thread_id}");
        }
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn feeds_replace_invalid_xml_characters(pool: PgPool) {
    let forum = public_forum(&pool, "feeds").await;
    let thread = thread_at(&pool, &forum, "/2024/mar/10/kaputt", "Kaputt\u{1}Betreff", utc(2024, 3, 10, 12, 0)).await;
    let app = App::new(pool).await;

    let feed = get_atom(&app, "/all/feeds/atom").await;
    assert_eq!(vec!["Kaputt Betreff"], entry_titles(&feed));

    let channel = get_rss(&app, &format!("/all/feeds/rss/{}", thread.thread_id)).await;
    assert_eq!(vec!["Kaputt Betreff"], item_titles(&channel));
}
