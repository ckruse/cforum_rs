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

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Response, StatusCode, header};
use cf_domains::accounts::User;
use cf_domains::badges::{Badge, BadgeType};
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_domains::live::LiveEvent;
use cf_domains::messages::{Flags, MessageFormat};
use cf_domains::notifications::ObjectType;
use cf_domains::settings::{Options, StandardView};
use cf_domains::threads::Thread;
use cf_fixtures::{
    BadgeBuilder, BadgeUserBuilder, ForumBuilder, MessageBuilder, NotificationBuilder, OptionsBuilder, SettingsBuilder,
    SubscriptionBuilder, ThreadBuilder, UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;
use tokio::sync::broadcast;

use super::App;

const SLUG: &str = "/2024/nov/17/show";
const UUID: &str = "5f0c9a7e-1b2d-4c3e-8f4a-6b7c8d9e0f1a";

async fn writable_forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(PermissionType::Write)
        .create(pool)
        .await
}

async fn public_forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(PermissionType::Read)
        .create(pool)
        .await
}

async fn thread(pool: &PgPool, forum: &Forum) -> Thread {
    ThreadBuilder::new()
        .forum(forum)
        .slug(SLUG)
        .message(MessageBuilder::new().subject("Wurzel").content("Inhalt der Wurzel"))
        .create(pool)
        .await
}

async fn badge(pool: &PgPool, badge_type: BadgeType) -> Badge {
    BadgeBuilder::new().badge_type(badge_type).create(pool).await
}

async fn user_with_badges(pool: &PgPool, score: i32, badges: &[&Badge]) -> User {
    let user = UserBuilder::new().score(score).create(pool).await;

    for badge in badges {
        BadgeUserBuilder::new().user(&user).badge(badge).create(pool).await;
    }

    user
}

fn message_path(forum: &Forum, message_id: i64) -> String {
    format!("/{}{SLUG}/{message_id}", forum.slug)
}

async fn get(app: &App, path: &str, user: Option<&User>, cookie: Option<&str>) -> Response<Body> {
    let mut request = cf_fixtures::get(path);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    if let Some(cookie) = cookie {
        request = request.cookie(cookie);
    }

    request.send(&app.router).await
}

async fn get_body(app: &App, path: &str, user: Option<&User>) -> String {
    let response = get(app, path, user, None).await;
    assert_eq!(StatusCode::OK, response.status());

    super::body_text(response).await
}

async fn read_ids(pool: &PgPool, user: &User) -> Vec<i64> {
    sqlx::query_scalar("SELECT message_id FROM read_messages WHERE user_id = $1 ORDER BY message_id")
        .bind(user.user_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn notification_oids(pool: &PgPool, user: &User) -> Vec<i64> {
    sqlx::query_scalar("SELECT oid FROM notifications WHERE recipient_id = $1 ORDER BY oid")
        .bind(user.user_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn user_with(pool: &PgPool, options: Options) -> User {
    let user = UserBuilder::new().create(pool).await;
    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(options)
        .create(pool)
        .await;

    user
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn renders_message_with_escaped_content(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .subject("Antwort")
        .content("<script>alert(1)</script>")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, answer.message_id), None).await;

    assert!(body.contains(&format!("id=\"m{}\"", answer.message_id)));
    assert!(body.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!body.contains("<script>alert(1)</script>"));
    assert!(body.contains("Inhalt der Wurzel"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn thread_feeds_are_linked_in_head_and_footer_but_not_in_subnav(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, thread.message_id), None).await;

    assert_eq!(
        2,
        body.matches(&format!("/show/feeds/atom/{}\"", thread.thread_id))
            .count()
    );
    assert_eq!(2, body.matches(&format!("/show/feeds/rss/{}\"", thread.thread_id)).count());
    assert!(!body.contains(">Atom-Feed</a>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn personal_lists_are_in_the_main_nav_for_signed_in_users_only(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let path = message_path(&forum, thread.message_id);

    let signed_in = get_body(&app, &path, Some(&user)).await;
    assert_eq!(
        1,
        signed_in
            .matches("/interesting\">als interessant markierte Beiträge</a>")
            .count()
    );

    let anonymous = get_body(&app, &path, None).await;
    assert!(!anonymous.contains("Meine Beiträge"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn renders_markdown_content(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .subject("Antwort")
        .content("# Titel\n\n*betont* und [Link](https://example.org/)[^1]\n\n[^1]: Fußnote\n-- \nSignatur")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, answer.message_id), None).await;
    let id = answer.message_id;

    assert!(body.contains("<h4>Titel</h4>"), "{body}");
    assert!(body.contains(&format!("<li id=\"fn-m{id}-1\" class=\"footnote-item\">")));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn renders_highlighted_mentions_with_status(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let mentioned = UserBuilder::new().username("Gerda").create(&pool).await;
    let viewer = user_with(
        &pool,
        OptionsBuilder::new()
            .highlighted_users(vec!["gerda".to_owned()])
            .build(),
    )
    .await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .subject("Antwort")
        .content("Hallo @Gerda!")
        .flags(Flags {
            mentions: vec![("Gerda".to_owned(), mentioned.user_id, false)],
            no_answer_admin: None,
            no_answer: false,
            accepted: false,
            flagged: None,
            flagged_dup_url: None,
            reason: None,
            custom_reason: None,
        })
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, answer.message_id), Some(&viewer)).await;

    assert!(body.contains("class=\"mention registered-user highlighted-user\""), "{body}");
    assert!(body.contains("@Gerda<span class=\"visually-hidden\"> (hervorgehobener Autor)</span></a>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn outputs_html_postings_unchanged_and_converts_legacy_postings(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let html = MessageBuilder::new()
        .thread(&thread)
        .subject("HTML")
        .format(MessageFormat::Html)
        .content("<p class=\"html-posting\">*kein Markdown*</p>")
        .create(&pool)
        .await;
    let legacy = MessageBuilder::new()
        .thread(&thread)
        .subject("Alt")
        .format(MessageFormat::Cforum)
        .content("&lt;b&gt;*alt*&lt;/b&gt;<br />[code]x[/code]")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, html.message_id), None).await;
    assert!(body.contains("<p class=\"html-posting\">*kein Markdown*</p>"));

    let body = get_body(&app, &message_path(&forum, legacy.message_id), None).await;
    assert!(body.contains("<p>&lt;b&gt;*alt*&lt;/b&gt;<br>\n<code>x</code></p>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn all_url_redirects_to_unlisted_forum(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("unlisted")
        .standard_permission(PermissionType::Read)
        .visible(false)
        .create(&pool)
        .await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;

    let response = get(&app, &format!("/all{SLUG}/{}", thread.message_id), None, None).await;

    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(
        Some(
            format!("http://localhost:4001{}#m{}", message_path(&forum, thread.message_id), thread.message_id).as_str()
        ),
        super::location(&response)
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unknown_or_invisible_messages_are_not_found(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let other_forum = public_forum(&pool, "other").await;
    let thread = thread(&pool, &forum).await;
    let deleted = MessageBuilder::new().thread(&thread).deleted(true).create(&pool).await;
    let below_deleted = MessageBuilder::new()
        .thread(&thread)
        .parent(&deleted)
        .create(&pool)
        .await;
    let other_thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/other")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    for path in [
        format!("/{}{SLUG}/abc", forum.slug),
        format!("/{}{SLUG}/{}", other_forum.slug, thread.message_id),
        message_path(&forum, other_thread.message_id),
        message_path(&forum, deleted.message_id),
        message_path(&forum, below_deleted.message_id),
        format!("/{}/2024/nov/17/unknown/{}", forum.slug, thread.message_id),
    ] {
        let response = get(&app, &path, None, None).await;
        assert_eq!(StatusCode::NOT_FOUND, response.status(), "{path}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn view_all_is_restricted_to_moderators(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let deleted = MessageBuilder::new().thread(&thread).deleted(true).create(&pool).await;
    let draft = MessageBuilder::new().thread(&thread).draft(true).create(&pool).await;
    let moderator_tools = badge(&pool, BadgeType::ModeratorTools).await;
    let moderator = user_with_badges(&pool, 0, &[&moderator_tools]).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let reader = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    for message_id in [deleted.message_id, draft.message_id] {
        let path = format!("{}?view_all=yes", message_path(&forum, message_id));

        for user in [None, Some(&reader)] {
            let response = get(&app, &path, user, None).await;
            assert_eq!(StatusCode::NOT_FOUND, response.status(), "{path}");
        }

        for user in [&moderator, &admin] {
            let response = get(&app, &path, Some(user), None).await;
            assert_eq!(StatusCode::OK, response.status(), "{path}");
        }
    }
}

async fn deleted_with_reason(pool: &PgPool, thread: &Thread) -> cf_domains::messages::Message {
    MessageBuilder::new()
        .thread(thread)
        .deleted(true)
        .content("geheimer Inhalt")
        .flags(Flags {
            reason: Some("spam".to_owned()),
            mentions: Vec::new(),
            no_answer_admin: None,
            no_answer: false,
            accepted: false,
            flagged: None,
            flagged_dup_url: None,
            custom_reason: None,
        })
        .create(pool)
        .await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deleted_message_shows_label_and_reason_but_no_content(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let deleted = deleted_with_reason(&pool, &thread).await;
    let app = App::new(pool).await;

    let body = get_body(&app, &format!("{}?rm=thread", message_path(&forum, deleted.message_id)), None).await;

    assert!(body.contains("Dieser Beitrag wurde gelöscht: Beitrag ist Spam."));
    assert!(!body.contains("geheimer Inhalt"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn readmode_param_switches_between_thread_and_nested_view(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .content("Inhalt der Antwort")
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let path = message_path(&forum, answer.message_id);
    let url = format!("http://localhost:4001{path}");
    let mid = answer.message_id;

    let body = get_body(&app, &format!("{path}?rm=thread"), None).await;
    assert!(body.contains("Inhalt der Antwort"));
    assert!(!body.contains("Inhalt der Wurzel"));
    let nav = subnav(&body);
    assert!(nav.contains(&format!("<a href=\"{url}?rm=nested#m{mid}\" rel=\"nofollow\">Nested-Ansicht</a>")));
    assert!(!nav.contains("Thread-Ansicht"));

    let body = get_body(&app, &format!("{path}?rm=nested"), Some(&user)).await;
    assert!(body.contains("Inhalt der Antwort"));
    assert!(body.contains("Inhalt der Wurzel"));
    assert!(body.contains(&format!("href=\"#m{mid}\">Zum aktuellen Beitrag")));
    let nav = subnav(&body);
    assert!(nav.contains(&format!("<a href=\"{url}?rm=thread#m{mid}\" rel=\"nofollow\">Thread-Ansicht</a>")));
    assert!(!nav.contains("Nested-Ansicht"));

    let body = get_body(&app, &format!("{}?rm=nested", message_path(&forum, thread.message_id)), None).await;
    assert!(!body.contains("Zum aktuellen Beitrag"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn readmode_cookie_applies_to_anonymous_users(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let app = App::new(pool).await;

    let response = get(&app, &message_path(&forum, answer.message_id), None, Some("cf_readmode=thread")).await;
    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(!body.contains("Inhalt der Wurzel"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn standard_view_setting_applies_to_signed_in_users(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = user_with(
        &pool,
        OptionsBuilder::new()
            .standard_view(Some(StandardView::ThreadView))
            .build(),
    )
    .await;
    let app = App::new(pool).await;

    let response = get(&app, &message_path(&forum, answer.message_id), Some(&user), Some("cf_readmode=nested")).await;
    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(!body.contains("Inhalt der Wurzel"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn tree_links_keep_readmode_param_for_signed_in_users(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    let body = get_body(&app, &format!("{}?rm=thread", message_path(&forum, answer.message_id)), Some(&user)).await;

    assert!(body.contains(&format!("{}?rm=thread#m{}", message_path(&forum, thread.message_id), thread.message_id)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn fetch_requests_do_not_mark_messages_read(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get(&message_path(&forum, thread.message_id))
        .header("sec-fetch-dest", "empty")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(Vec::<i64>::new(), read_ids(&pool, &user).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn thread_view_marks_only_shown_message_read(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    get_body(&app, &format!("{}?rm=thread", message_path(&forum, answer.message_id)), Some(&user)).await;

    assert_eq!(vec![answer.message_id], read_ids(&pool, &user).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn nested_view_marks_whole_thread_read(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    get_body(&app, &format!("{}?rm=nested", message_path(&forum, answer.message_id)), Some(&user)).await;

    let mut expected = vec![thread.message_id, answer.message_id];
    expected.sort_unstable();
    assert_eq!(expected, read_ids(&pool, &user).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn archived_threads_are_not_marked_read(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .archived(true)
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    get_body(&app, &message_path(&forum, thread.message_id), Some(&user)).await;

    assert!(read_ids(&pool, &user).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn showing_deletes_notifications_of_shown_messages(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    NotificationBuilder::new()
        .recipient(&user)
        .oid(answer.message_id)
        .otype(ObjectType::MessageAnswer)
        .create(&pool)
        .await;
    NotificationBuilder::new()
        .recipient(&user)
        .oid(thread.message_id)
        .otype(ObjectType::MessageMention)
        .create(&pool)
        .await;
    NotificationBuilder::new()
        .recipient(&user)
        .oid(answer.message_id)
        .otype(ObjectType::Badge)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    get_body(&app, &format!("{}?rm=thread", message_path(&forum, answer.message_id)), Some(&user)).await;

    let mut expected = vec![thread.message_id, answer.message_id];
    expected.sort_unstable();
    assert_eq!(expected, notification_oids(&pool, &user).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn notifications_stay_when_deleting_is_disabled(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = user_with(&pool, OptionsBuilder::new().delete_read_notifications(Some(false)).build()).await;
    NotificationBuilder::new()
        .recipient(&user)
        .oid(thread.message_id)
        .otype(ObjectType::MessageAnswer)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    get_body(&app, &message_path(&forum, thread.message_id), Some(&user)).await;

    assert_eq!(vec![thread.message_id], notification_oids(&pool, &user).await);
}

fn counts_changed_for(events: &mut broadcast::Receiver<Arc<LiveEvent>>, user: &User) -> usize {
    std::iter::from_fn(|| events.try_recv().ok())
        .filter(|event| matches!(&**event, LiveEvent::CountsChanged(ids) if ids.contains(&user.user_id)))
        .count()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn showing_unread_thread_publishes_counts_changed(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let mut events = app.state.live.subscribe();

    get_body(&app, &message_path(&forum, thread.message_id), Some(&user)).await;

    assert_eq!(1, counts_changed_for(&mut events, &user));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn showing_read_thread_publishes_no_counts_changed(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    cf_domains::messages::mark_messages_read(&[thread.message_id], user.user_id, &pool)
        .await
        .unwrap();
    let app = App::new(pool).await;
    let mut events = app.state.live.subscribe();

    get_body(&app, &message_path(&forum, thread.message_id), Some(&user)).await;

    assert_eq!(0, counts_changed_for(&mut events, &user));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn showing_read_thread_with_notifications_publishes_counts_changed(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    cf_domains::messages::mark_messages_read(&[thread.message_id], user.user_id, &pool)
        .await
        .unwrap();
    NotificationBuilder::new()
        .recipient(&user)
        .oid(thread.message_id)
        .otype(ObjectType::MessageAnswer)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;
    let mut events = app.state.live.subscribe();

    get_body(&app, &message_path(&forum, thread.message_id), Some(&user)).await;

    assert_eq!(1, counts_changed_for(&mut events, &user));
    assert!(notification_oids(&pool, &user).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn thread_url_redirects_to_root_message(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;

    let response = get(&app, &format!("/{}{SLUG}", forum.slug), None, None).await;

    assert_eq!(StatusCode::FOUND, response.status());
    assert_eq!(
        Some(
            format!("http://localhost:4001{}#m{}", message_path(&forum, thread.message_id), thread.message_id).as_str()
        ),
        super::location(&response)
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unknown_thread_url_is_not_found(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let app = App::new(pool).await;

    let response = get(&app, &format!("/{}/2024/nov/17/unknown", forum.slug), None, None).await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn answer_link_depends_on_forum_permission(pool: PgPool) {
    let read_only = public_forum(&pool, "readonly").await;
    let writable = writable_forum(&pool, "writable").await;
    let ro_thread = ThreadBuilder::new()
        .forum(&read_only)
        .slug("/2024/nov/17/read-only")
        .create(&pool)
        .await;
    let rw_thread = thread(&pool, &writable).await;
    let app = App::new(pool).await;

    let body =
        get_body(&app, &format!("/{}/2024/nov/17/read-only/{}", read_only.slug, ro_thread.message_id), None).await;
    assert!(!body.contains(">Antworten</a>"));

    let body = get_body(&app, &message_path(&writable, rw_thread.message_id), None).await;
    assert!(body.contains(&format!("{}/{}/new\" rel=\"nofollow\"", SLUG, rw_thread.message_id)));
    assert!(body.contains(">Mit Zitat antworten</a>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn no_answer_link_in_archived_threads(pool: PgPool) {
    let forum = writable_forum(&pool, "show").await;
    let archived = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .archived(true)
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, archived.message_id), None).await;
    assert!(!body.contains(">Antworten</a>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn edit_link_only_for_owners(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let author = UserBuilder::new().create(&pool).await;
    let stranger = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .message(MessageBuilder::new().user_id(author.user_id))
        .create(&pool)
        .await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));

    let body = get_body(&app, &path, Some(&author)).await;
    assert!(body.contains(&format!("{}/{}/edit", SLUG, thread.message_id)));

    let body = get_body(&app, &path, Some(&stranger)).await;
    assert!(!body.contains(">Bearbeiten</a>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn anonymous_authors_edit_by_cookie_without_page_cache(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .message(MessageBuilder::new().uuid(UUID))
        .create(&pool)
        .await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));
    let owner_cookie = format!("cforum_user={UUID}");

    let body = get_body(&app, &path, None).await;
    assert!(!body.contains(">Bearbeiten</a>"));

    let response = get(&app, &path, None, Some(&owner_cookie)).await;
    assert_eq!(StatusCode::OK, response.status());
    assert!(super::body_text(response).await.contains(">Bearbeiten</a>"));

    let response = get(&app, &path, None, Some("cforum_user=someone-else")).await;
    assert!(!super::body_text(response).await.contains(">Bearbeiten</a>"));

    let body = get_body(&app, &path, None).await;
    assert!(!body.contains(">Bearbeiten</a>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn user_actions_and_mail_link_for_signed_in_users(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let author = UserBuilder::new().create(&pool).await;
    let reader = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .message(MessageBuilder::new().user_id(author.user_id))
        .create(&pool)
        .await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));

    let body = get_body(&app, &path, None).await;
    assert!(!body.contains("markiere Beitrag als ungelesen"));
    assert!(!body.contains("Nachricht an den Autor"));

    let body = get_body(&app, &path, Some(&reader)).await;
    assert!(body.contains("markiere Beitrag als ungelesen"));
    assert!(body.contains(&format!("mails/new?message_id={}", thread.message_id)));

    let body = get_body(&app, &path, Some(&author)).await;
    assert!(!body.contains("Nachricht an den Autor"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn vote_buttons_need_badges(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let upvoter = user_with_badges(&pool, 10, &[&badge(&pool, BadgeType::Upvote).await]).await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));
    let upvote = format!("{}/{}/upvote", SLUG, thread.message_id);
    let downvote = format!("{}/{}/downvote", SLUG, thread.message_id);

    let body = get_body(&app, &path, None).await;
    assert!(!body.contains(&upvote));

    let body = get_body(&app, &path, Some(&upvoter)).await;
    assert!(body.contains(&upvote));
    assert!(!body.contains(&downvote));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn retag_link_for_retag_badge(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let retagger = user_with_badges(&pool, 0, &[&badge(&pool, BadgeType::Retag).await]).await;
    let reader = UserBuilder::new().create(&pool).await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));

    assert!(
        get_body(&app, &path, Some(&retagger))
            .await
            .contains("Tags neu vergeben")
    );
    assert!(!get_body(&app, &path, Some(&reader)).await.contains("Tags neu vergeben"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn thread_starter_may_accept_answers(pool: PgPool) {
    let forum = writable_forum(&pool, "show").await;
    let starter = UserBuilder::new().create(&pool).await;
    let reader = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .message(MessageBuilder::new().user_id(starter.user_id))
        .create(&pool)
        .await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, answer.message_id));
    let accept = format!("{}/{}/accept", SLUG, answer.message_id);

    let body = get_body(&app, &path, Some(&starter)).await;
    assert!(body.contains(&accept));

    let body = get_body(&app, &path, Some(&reader)).await;
    assert!(!body.contains(&accept));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admins_get_admin_view_and_admin_actions(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let reader = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));

    let body = get_body(&app, &path, Some(&reader)).await;
    assert!(!body.contains("Administrator-Ansicht"));

    let body = get_body(&app, &path, Some(&admin)).await;
    assert!(body.contains("rel=\"nofollow\">Administrator-Ansicht</a>"));
    assert!(!body.contains("diesen Beitrag löschen"));

    let body = get_body(&app, &format!("{path}&view_all=yes"), Some(&admin)).await;
    assert!(body.contains("Administrator-Ansicht deaktivieren"));
    assert!(body.contains("diesen Beitrag löschen"));
    assert!(body.contains("Thread anpinnen"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn secondary_and_moderation_actions_are_grouped_for_disclosure(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let reader = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));
    let panel = format!("id=\"m{}-more-actions\"", thread.message_id);

    let body = get_body(&app, &path, Some(&reader)).await;
    let start = body.find(&panel).expect("more actions panel");
    let more = &body[start..start + body[start..].find("</div>").expect("end of panel")];
    assert!(more.contains("Beitrag melden"));
    assert!(!more.contains(">Antworten</a>"));
    assert!(!body.contains("data-disclosure-label=\"Moderation\""));

    let body = get_body(&app, &format!("{path}&view_all=yes"), Some(&admin)).await;
    assert!(body.contains(&format!("id=\"m{}-moderation\"", thread.message_id)));
}

fn robots(response: &Response<Body>) -> Option<&str> {
    response
        .headers()
        .get("x-robots-tag")
        .and_then(|value| value.to_str().ok())
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn readmode_query_is_marked_noindex(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;
    let path = message_path(&forum, thread.message_id);

    let plain = get(&app, &path, None, None).await;
    assert_eq!(None, robots(&plain));

    let variant = get(&app, &format!("{path}?rm=thread"), None, None).await;
    assert_eq!(Some("noindex, follow"), robots(&variant));

    let first = get(&app, &format!("{path}?rm=thread"), None, Some("cf_readmode=thread")).await;
    let second = get(&app, &format!("{path}?rm=thread"), None, Some("cf_readmode=thread")).await;
    assert_eq!(Some("noindex, follow"), robots(&first));
    assert_eq!(Some("hit"), second.headers().get("x-cache").and_then(|value| value.to_str().ok()));
    assert_eq!(Some("noindex, follow"), robots(&second));

    let cookie_only = get(&app, &path, None, Some("cf_readmode=thread")).await;
    assert_eq!(
        Some("hit"),
        cookie_only
            .headers()
            .get("x-cache")
            .and_then(|value| value.to_str().ok())
    );
    assert_eq!(None, robots(&cookie_only));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn message_view_links_canonical_url_without_view_params(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;
    let path = message_path(&forum, thread.message_id);

    let body = get_body(&app, &format!("{path}?rm=thread"), None).await;

    assert!(body.contains(&format!("<link rel=\"canonical\" href=\"http://localhost:4001{path}\">")), "{body}");
}

fn subnav(body: &str) -> &str {
    let start = body.find("class=\"subnav cf-button-nav-list\"").expect("subnav");
    let end = start + body[start..].find("</nav>").expect("end of subnav");

    &body[start..end]
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn messages_of_unreadable_forums_are_not_found(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("private")
        .standard_permission(PermissionType::Private)
        .create(&pool)
        .await;
    let thread = thread(&pool, &forum).await;
    let reader = UserBuilder::new().create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = message_path(&forum, thread.message_id);

    let response = get(&app, &path, Some(&reader), None).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());
    assert!(!super::body_text(response).await.contains("Inhalt der Wurzel"));
    assert!(read_ids(&pool, &reader).await.is_empty());

    assert!(get_body(&app, &path, Some(&admin)).await.contains("Inhalt der Wurzel"));
}

fn action_path(forum: &Forum, message_id: i64, action: &str) -> String {
    format!("{}/{action}", message_path(forum, message_id))
}

async fn post_action(app: &App, path: &str, user: Option<&User>, return_to: &str) -> Response<Body> {
    let mut request = cf_fixtures::post(path).form(&[("return_to", return_to)]);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    request.send(&app.router).await
}

async fn subscription_count(pool: &PgPool, user: &User, message_id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM subscriptions WHERE user_id = $1 AND message_id = $2")
        .bind(user.user_id)
        .bind(message_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn interesting_count(pool: &PgPool, user: &User, message_id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM interesting_messages WHERE user_id = $1 AND message_id = $2")
        .bind(user.user_id)
        .bind(message_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn subscribe_from_message_page_jumps_to_message(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let return_to = format!("http://localhost:4001{}", message_path(&forum, thread.message_id));
    let path = action_path(&forum, thread.message_id, "subscribe");
    let response = post_action(&app, &path, Some(&user), &return_to).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(format!("{return_to}#m{}", thread.message_id).as_str()), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Die Nachricht wurde erfolgreich abonniert.")),
        super::flash(&app.store, &response).await
    );
    assert_eq!(1, subscription_count(&pool, &user, thread.message_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn subscribe_from_index_jumps_to_thread(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    let return_to = "http://localhost:4001/all?p=2";
    let path = action_path(&forum, thread.message_id, "subscribe");
    let response = post_action(&app, &path, Some(&user), return_to).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(format!("{return_to}#t{}", thread.thread_id).as_str()), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unsubscribe_removes_subscription(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    SubscriptionBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let path = action_path(&forum, thread.message_id, "unsubscribe");
    let response = post_action(&app, &path, Some(&user), "http://localhost:4001/all").await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(serde_json::json!("Die Nachricht wurde erfolgreich deabonniert.")),
        super::flash(&app.store, &response).await
    );
    assert_eq!(0, subscription_count(&pool, &user, thread.message_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn interesting_and_boring_toggle_mark(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;
    let return_to = "http://localhost:4001/all";

    let path = action_path(&forum, thread.message_id, "interesting");
    let response = post_action(&app, &path, Some(&user), return_to).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(serde_json::json!("Die Nachricht wurde erfolgreich als interessant markiert.")),
        super::flash(&app.store, &response).await
    );
    assert_eq!(1, interesting_count(&pool, &user, thread.message_id).await);

    let path = action_path(&forum, thread.message_id, "boring");
    let response = post_action(&app, &path, Some(&user), return_to).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(serde_json::json!("Die Nachricht ist nicht länger als interessant markiert.")),
        super::flash(&app.store, &response).await
    );
    assert_eq!(0, interesting_count(&pool, &user, thread.message_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unread_removes_read_mark_and_jumps_to_thread_in_index(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    cf_domains::messages::mark_messages_read(&[thread.message_id], user.user_id, &pool)
        .await
        .unwrap();
    let app = App::new(pool.clone()).await;

    let return_to = format!("http://localhost:4001{}", message_path(&forum, thread.message_id));
    let path = action_path(&forum, thread.message_id, "unread");
    let response = post_action(&app, &path, Some(&user), &return_to).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(format!("http://localhost:4001/{}#t{}", forum.slug, thread.thread_id).as_str()),
        super::location(&response)
    );
    assert_eq!(
        Some(serde_json::json!("Der Beitrag wurde als ungelesen markiert.")),
        super::flash(&app.store, &response).await
    );
    assert_eq!(Vec::<i64>::new(), read_ids(&pool, &user).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unread_returns_to_pages_outside_the_thread(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let return_to = format!("http://localhost:4001/{}?unread=yes&page=2", forum.slug);
    let path = action_path(&forum, thread.message_id, "unread");
    let response = post_action(&app, &path, Some(&user), &return_to).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(format!("{return_to}#t{}", thread.thread_id).as_str()), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unread_answers_json_requests_with_message(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::post(&action_path(&forum, thread.message_id, "unread"))
        .form(&[])
        .header(header::ACCEPT, "application/json")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body: serde_json::Value = serde_json::from_str(&super::body_text(response).await).unwrap();
    assert_eq!(serde_json::json!({ "message": "Der Beitrag wurde als ungelesen markiert." }), body);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unread_is_forbidden_in_archived_threads(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .archived(true)
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let path = action_path(&forum, thread.message_id, "unread");
    let response = post_action(&app, &path, Some(&user), "http://localhost:4001/all").await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn adding_actions_are_not_found_on_deleted_messages(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let deleted = deleted_with_reason(&pool, &thread).await;
    let user = UserBuilder::new().create(&pool).await;
    cf_domains::messages::mark_messages_read(&[deleted.message_id], user.user_id, &pool)
        .await
        .unwrap();
    let app = App::new(pool.clone()).await;

    for action in ["subscribe", "interesting", "unread"] {
        let path = action_path(&forum, deleted.message_id, action);
        let response = post_action(&app, &path, Some(&user), "http://localhost:4001/all").await;

        assert_eq!(StatusCode::NOT_FOUND, response.status(), "{action}");
    }

    assert_eq!(0, subscription_count(&pool, &user, deleted.message_id).await);
    assert_eq!(0, interesting_count(&pool, &user, deleted.message_id).await);
    assert_eq!(vec![deleted.message_id], read_ids(&pool, &user).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn removing_actions_still_work_on_deleted_messages(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let deleted = deleted_with_reason(&pool, &thread).await;
    let user = UserBuilder::new().create(&pool).await;
    SubscriptionBuilder::new()
        .user(&user)
        .message_id(deleted.message_id)
        .create(&pool)
        .await;
    cf_domains::messages::mark_interesting(user.user_id, deleted.message_id, &pool)
        .await
        .unwrap();
    let app = App::new(pool.clone()).await;

    for action in ["unsubscribe", "boring"] {
        let path = action_path(&forum, deleted.message_id, action);
        let response = post_action(&app, &path, Some(&user), "http://localhost:4001/all").await;

        assert_eq!(StatusCode::SEE_OTHER, response.status(), "{action}");
    }

    assert_eq!(0, subscription_count(&pool, &user, deleted.message_id).await);
    assert_eq!(0, interesting_count(&pool, &user, deleted.message_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn message_actions_reject_message_of_other_thread(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    thread(&pool, &forum).await;
    let other = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/other")
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let path = action_path(&forum, other.message_id, "subscribe");
    let response = post_action(&app, &path, Some(&user), "http://localhost:4001/all").await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
    assert_eq!(0, subscription_count(&pool, &user, other.message_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn message_actions_require_login(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;

    let path = action_path(&forum, thread.message_id, "subscribe");
    let response = post_action(&app, &path, None, "http://localhost:4001/all").await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

fn posting_classes(body: &str, message_id: i64) -> String {
    let marker = format!("\" id=\"m{message_id}\" aria-labelledby");
    let end = body.find(&marker).expect("posting not found");
    let start = body[..end].rfind("<article class=\"").expect("article not found") + "<article class=\"".len();

    body[start..end].to_owned()
}

fn has_class(classes: &str, class: &str) -> bool {
    classes.split_whitespace().any(|c| c == class)
}

async fn fold_user(pool: &PgPool, fold: bool) -> User {
    user_with(pool, OptionsBuilder::new().fold_read_nested(Some(fold)).build()).await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn fold_read_nested_folds_messages_read_before(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let read = MessageBuilder::new().thread(&thread).create(&pool).await;
    let unread = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = fold_user(&pool, true).await;
    cf_domains::messages::mark_messages_read(&[thread.message_id, read.message_id], user.user_id, &pool)
        .await
        .unwrap();
    let app = App::new(pool.clone()).await;

    let body = get_body(&app, &format!("{}?rm=nested", message_path(&forum, thread.message_id)), Some(&user)).await;

    assert!(body.contains("id=\"postings\" tabindex=\"-1\" data-fold"));
    assert!(has_class(&posting_classes(&body, read.message_id), "folded"));
    assert!(!has_class(&posting_classes(&body, unread.message_id), "folded"));
    assert!(!has_class(&posting_classes(&body, thread.message_id), "folded"), "the active message stays open");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn messages_are_not_folded_without_the_option_or_in_thread_view(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let without = fold_user(&pool, false).await;
    let with = fold_user(&pool, true).await;
    for user in [&without, &with] {
        cf_domains::messages::mark_messages_read(&[answer.message_id], user.user_id, &pool)
            .await
            .unwrap();
    }
    let app = App::new(pool.clone()).await;

    let body = get_body(&app, &format!("{}?rm=nested", message_path(&forum, thread.message_id)), Some(&without)).await;
    assert!(!body.contains("data-fold"));
    assert!(!has_class(&posting_classes(&body, answer.message_id), "folded"));

    let body = get_body(&app, &format!("{}?rm=thread", message_path(&forum, answer.message_id)), Some(&with)).await;
    assert!(!body.contains("data-fold"));
    assert!(!body.contains("folded"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn archived_messages_are_not_folded(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .archived(true)
        .create(&pool)
        .await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = fold_user(&pool, true).await;
    cf_domains::messages::mark_messages_read(&[answer.message_id], user.user_id, &pool)
        .await
        .unwrap();
    let app = App::new(pool.clone()).await;

    let body = get_body(&app, &format!("{}?rm=nested", message_path(&forum, thread.message_id)), Some(&user)).await;

    assert!(!has_class(&posting_classes(&body, answer.message_id), "folded"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn mark_nested_read_via_js_leaves_nested_view_unread(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = user_with(&pool, OptionsBuilder::new().mark_nested_read_via_js(Some(true)).build()).await;
    let app = App::new(pool.clone()).await;

    let body = get_body(&app, &format!("{}?rm=nested", message_path(&forum, answer.message_id)), Some(&user)).await;

    assert!(body.contains(&format!("data-mark-read=\"http://localhost:4001/show{SLUG}/mark-read\"")));
    assert_eq!(Vec::<i64>::new(), read_ids(&pool, &user).await);

    let body = get_body(&app, &format!("{}?rm=thread", message_path(&forum, answer.message_id)), Some(&user)).await;

    assert!(!body.contains("data-mark-read"));
    assert_eq!(vec![answer.message_id], read_ids(&pool, &user).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn thread_tree_hides_zero_scores(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .content("Inhalt der Antwort")
        .upvotes(2)
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &format!("{}?rm=thread", message_path(&forum, answer.message_id)), None).await;
    let tree = &body[body.find("id=\"thread-tree\"").unwrap_or_default()..];

    assert_eq!(1, tree.matches("<span class=\"votes\">").count());
    assert!(tree.contains("<span class=\"votes\"><span aria-hidden=\"true\">2</span>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn thread_tree_marks_set_message_actions(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .content("Inhalt der Antwort")
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    cf_domains::messages::mark_interesting(user.user_id, answer.message_id, &pool)
        .await
        .unwrap();
    let app = App::new(pool).await;

    let body = get_body(&app, &format!("{}?rm=thread", message_path(&forum, answer.message_id)), Some(&user)).await;

    assert_eq!(
        1,
        body.matches("class=\"icon-button is-set\" title=\"Nicht mehr interessant\"")
            .count()
    );
}
