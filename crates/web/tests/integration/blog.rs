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

use axum::http::{StatusCode, header};
use cf_domains::accounts::User;
use cf_domains::forums::{Forum, ForumType};
use cf_domains::groups::AccessLevel;
use cf_domains::messages::MessageFormat;
use cf_domains::threads::Thread;
use cf_fixtures::{
    ForumBuilder, InvisibleThreadBuilder, MessageBuilder, MessageTagBuilder, TagBuilder, ThreadBuilder, UserBuilder,
};
use jiff::civil::date;
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, x_cache};

const BLOG_HOST: &str = "blog.localhost:4001";
const BLOG: &str = "http://blog.localhost:4001";

fn utc(year: i16, month: i8, day: i8) -> DateTime {
    date(year, month, day).at(12, 0, 0, 0).into()
}

async fn blog_forum(pool: &PgPool, slug: &str, host: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Weblog {slug}"))
        .forum_type(ForumType::Blog)
        .host(host)
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(pool)
        .await
}

async fn article(pool: &PgPool, forum: &Forum, slug: &str, subject: &str, created_at: DateTime) -> Thread {
    ThreadBuilder::new()
        .forum(forum)
        .slug(slug)
        .created_at(created_at)
        .message(
            MessageBuilder::new()
                .subject(subject)
                .format(MessageFormat::MarkdownBlog)
                .content(format!("Einleitung zu {subject}\n\nZweiter Absatz von {subject}")),
        )
        .create(pool)
        .await
}

async fn get(app: &App, host: &str, path: &str) -> (StatusCode, Option<String>, String) {
    let response = cf_fixtures::get(path)
        .header(header::HOST, host)
        .send(&app.router)
        .await;
    let status = response.status();
    let location = response
        .headers()
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);

    (status, location, super::body_text(response).await)
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_lists_articles_of_the_host_forum_only(pool: PgPool) {
    let blog = blog_forum(&pool, "weblog", BLOG_HOST).await;
    let other = blog_forum(&pool, "other", "other.localhost:4001").await;
    article(&pool, &blog, "/2024/nov/01/older", "Älterer Artikel", utc(2024, 11, 1)).await;
    article(&pool, &blog, "/2024/nov/05/newer", "Neuer Artikel", utc(2024, 11, 5)).await;
    article(&pool, &other, "/2024/nov/03/foreign", "Fremder Artikel", utc(2024, 11, 3)).await;
    ThreadBuilder::new()
        .forum(&blog)
        .slug("/2024/nov/04/draft")
        .message(MessageBuilder::new().subject("Geheimer Entwurf").draft(true))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let (status, _, body) = get(&app, BLOG_HOST, "/").await;

    assert_eq!(StatusCode::OK, status);
    assert!(body.contains("Neuer Artikel"), "{body}");
    assert!(body.contains("Älterer Artikel"), "{body}");
    assert!(!body.contains("Fremder Artikel"), "{body}");
    assert!(!body.contains("Geheimer Entwurf"), "{body}");
    assert!(body.contains("Einleitung zu Neuer Artikel"), "{body}");
    assert!(!body.contains("Zweiter Absatz von Neuer Artikel"), "{body}");
    assert!(body.contains(&format!("href=\"{BLOG}/2024/nov/05/newer\"")), "{body}");
    assert!(body.find("Neuer Artikel") < body.find("Älterer Artikel"), "{body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn article_shows_content_comments_and_neighbours(pool: PgPool) {
    let blog = blog_forum(&pool, "weblog", BLOG_HOST).await;
    let first = article(&pool, &blog, "/2024/nov/01/first", "Erster", utc(2024, 11, 1)).await;
    let second = article(&pool, &blog, "/2024/nov/05/second", "Zweiter", utc(2024, 11, 5)).await;
    let third = article(&pool, &blog, "/2024/nov/09/third", "Dritter", utc(2024, 11, 9)).await;
    MessageBuilder::new()
        .thread(&second)
        .subject("Re: Zweiter")
        .author("Kommentator")
        .content("Ein kluger Kommentar")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let (status, _, body) = get(&app, BLOG_HOST, "/2024/nov/05/second").await;

    assert_eq!(StatusCode::OK, status);
    assert!(body.contains("Zweiter Absatz von Zweiter"), "{body}");
    assert!(body.contains("Ein kluger Kommentar"), "{body}");
    assert!(body.contains(&format!("href=\"{BLOG}{}\" rel=\"prev\"", first.slug)), "{body}");
    assert!(body.contains(&format!("href=\"{BLOG}{}\" rel=\"next\"", third.slug)), "{body}");
    assert!(body.contains("Kommentar schreiben"), "{body}");
    assert!(body.contains(">Antworten</a>"), "{body}");
    assert!(body.contains("data-inline-answer"), "{body}");
    assert!(!body.contains(">Bearbeiten</a>"), "{body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deleted_articles_hide_their_text(pool: PgPool) {
    let blog = blog_forum(&pool, "weblog", BLOG_HOST).await;
    let deleted = article(&pool, &blog, "/2024/nov/05/deleted", "Gelöscht", utc(2024, 11, 5)).await;
    sqlx::query!(
        r#"UPDATE messages SET deleted = true, flags = jsonb_set(flags, '{reason}', '"spam"') WHERE thread_id = $1"#,
        deleted.thread_id
    )
    .execute(&pool)
    .await
    .unwrap();
    let app = App::new(pool).await;

    let (status, _, body) = get(&app, BLOG_HOST, "/2024/nov/05/deleted").await;

    assert_eq!(StatusCode::OK, status);
    assert!(body.contains("gelöscht"), "{body}");
    assert!(!body.contains("Zweiter Absatz von Gelöscht"), "{body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn numeric_months_redirect_to_month_names(pool: PgPool) {
    let blog = blog_forum(&pool, "weblog", BLOG_HOST).await;
    article(&pool, &blog, "/2024/nov/05/post", "Artikel", utc(2024, 11, 5)).await;
    let app = App::new(pool).await;

    let cases = [
        ("/2024/11/05/post", format!("{BLOG}/2024/nov/05/post")),
        ("/2024/11", format!("{BLOG}/2024/nov")),
    ];

    for (path, location) in cases {
        let (status, actual, _) = get(&app, BLOG_HOST, path).await;

        assert_eq!(StatusCode::MOVED_PERMANENTLY, status, "{path}");
        assert_eq!(Some(location), actual, "{path}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn archive_and_tags_list_articles(pool: PgPool) {
    let blog = blog_forum(&pool, "weblog", BLOG_HOST).await;
    let forum = ForumBuilder::new()
        .slug("self")
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    let tagged = article(&pool, &blog, "/2023/mar/10/tagged", "Getaggt", utc(2023, 3, 10)).await;
    article(&pool, &blog, "/2024/nov/05/untagged", "Ohne Tag", utc(2024, 11, 5)).await;
    let forum_thread = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().subject("Forenbeitrag"))
        .create(&pool)
        .await;
    let tag = TagBuilder::new().tag_name("CSS").slug("css").create(&pool).await;
    MessageTagBuilder::new()
        .tag(&tag)
        .message_id(tagged.message_id)
        .create(&pool)
        .await;
    MessageTagBuilder::new()
        .tag(&tag)
        .message_id(forum_thread.message_id)
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let (status, _, body) = get(&app, BLOG_HOST, "/archive").await;
    assert_eq!(StatusCode::OK, status);
    assert!(
        body.contains(&format!("<a href=\"{BLOG}/2023/mar\">Mär<span class=\"full-month\">z</span></a>")),
        "{body}"
    );
    assert!(body.contains(&format!("href=\"{BLOG}/archive\" aria-current=\"page\"")), "{body}");

    let (status, _, body) = get(&app, BLOG_HOST, "/2023/mar").await;
    assert_eq!(StatusCode::OK, status);
    assert!(body.contains("<h1>Archiv: März 2023</h1>"), "{body}");
    assert!(body.contains("Getaggt"), "{body}");
    assert!(!body.contains("Ohne Tag"), "{body}");

    let (status, _, body) = get(&app, BLOG_HOST, "/tags").await;
    assert_eq!(StatusCode::OK, status);
    assert!(
        body.contains(&format!(
            "href=\"{BLOG}/tags/css\">CSS</a> <span class=\"count\">(1<span class=\"visually-hidden\"> \
             Artikel</span>)</span>"
        )),
        "{body}"
    );

    let (status, _, body) = get(&app, BLOG_HOST, "/tags/css").await;
    assert_eq!(StatusCode::OK, status);
    assert!(body.contains("Getaggt"), "{body}");
    assert!(!body.contains("Ohne Tag"), "{body}");
    assert!(!body.contains("Forenbeitrag"), "{body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn feeds_link_to_blog_urls(pool: PgPool) {
    let blog = blog_forum(&pool, "weblog", BLOG_HOST).await;
    article(&pool, &blog, "/2024/nov/05/post", "Artikel", utc(2024, 11, 5)).await;
    let app = App::new(pool).await;

    for path in ["/feed/atom", "/feed/rss"] {
        let (status, _, body) = get(&app, BLOG_HOST, path).await;

        assert_eq!(StatusCode::OK, status, "{path}");
        assert!(body.contains(&format!("{BLOG}/2024/nov/05/post")), "{path}: {body}");
        assert!(!body.contains("localhost:4001/weblog/"), "{path}: {body}");
    }

    let (status, location, _) = get(&app, BLOG_HOST, "/feed").await;
    assert_eq!(StatusCode::MOVED_PERMANENTLY, status);
    assert_eq!(Some(format!("{BLOG}/feed/rss")), location);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unknown_and_hidden_blogs_are_not_found(pool: PgPool) {
    ForumBuilder::new()
        .slug("hidden")
        .forum_type(ForumType::Blog)
        .host("hidden.localhost:4001")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let (status, _, _) = get(&app, "hidden.localhost:4001", "/").await;
    assert_eq!(StatusCode::NOT_FOUND, status);

    let (status, _, _) = get(&app, "localhost:4001", "/__blog/").await;
    assert_eq!(StatusCode::NOT_FOUND, status);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_view_marks_weblog_article_and_links_canonical(pool: PgPool) {
    let blog = blog_forum(&pool, "weblog", BLOG_HOST).await;
    let thread = ThreadBuilder::new()
        .forum(&blog)
        .slug("/2024/nov/05/post")
        .message(
            MessageBuilder::new()
                .subject("Artikel")
                .thumbnail("bild.png")
                .thumbnail_alt("Ein Bild"),
        )
        .create(&pool)
        .await;
    let comment = MessageBuilder::new().thread(&thread).create(&pool).await;
    let app = App::new(pool).await;

    let path = format!("/weblog/2024/nov/05/post/{}", thread.message_id);
    let (status, _, body) = get(&app, "localhost:4001", &path).await;

    assert_eq!(StatusCode::OK, status);
    assert!(body.contains("cf-weblog-article"), "{body}");
    assert!(body.contains(&format!("<link rel=\"canonical\" href=\"{BLOG}/2024/nov/05/post\">")), "{body}");
    assert!(
        body.contains(&format!(
            "<img src=\"http://localhost:4001/uploads/thumbnails/{}/bild.png\" class=\"cf-weblog-article-thumbnail\" \
             alt=\"Ein Bild\">",
            thread.message_id
        )),
        "{body}"
    );

    for query in ["", "?rm=thread"] {
        let path = format!("/weblog/2024/nov/05/post/{}{query}", comment.message_id);
        let (_, _, body) = get(&app, "localhost:4001", &path).await;

        assert!(body.contains(&format!("<link rel=\"canonical\" href=\"{BLOG}/2024/nov/05/post\">")), "{path}: {body}");
    }
}

async fn get_as(app: &App, user: &User, path: &str) -> (StatusCode, String) {
    let session = super::logged_in_session(&app.store, user).await;
    let response = cf_fixtures::get(path)
        .header(header::HOST, BLOG_HOST)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    let status = response.status();

    (status, super::body_text(response).await)
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_toggle_the_administrator_view(pool: PgPool) {
    let blog = blog_forum(&pool, "weblog", BLOG_HOST).await;
    article(&pool, &blog, "/2024/nov/05/visible", "Sichtbarer Artikel", utc(2024, 11, 5)).await;
    ThreadBuilder::new()
        .forum(&blog)
        .slug("/2024/nov/06/deleted")
        .created_at(utc(2024, 11, 6))
        .message(MessageBuilder::new().subject("Gelöschter Artikel").deleted(true))
        .create(&pool)
        .await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool).await;

    let (status, _, body) = get(&app, BLOG_HOST, "/").await;
    assert_eq!(StatusCode::OK, status);
    assert!(!body.contains("Administrator-Ansicht"), "{body}");
    assert!(!body.contains("Gelöschter Artikel"), "{body}");

    let (status, body) = get_as(&app, &moderator, "/").await;
    assert_eq!(StatusCode::OK, status);
    assert!(
        body.contains(&format!("<a href=\"{BLOG}/?view_all=yes\" rel=\"nofollow\">Administrator-Ansicht</a>")),
        "{body}"
    );
    assert!(!body.contains("Gelöschter Artikel"), "{body}");

    let (status, body) = get_as(&app, &moderator, "/?view_all=yes").await;
    assert_eq!(StatusCode::OK, status);
    assert!(body.contains("Gelöschter Artikel"), "{body}");
    assert!(body.contains("Administrator-Ansicht deaktivieren"), "{body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn hidden_threads_are_listed_in_the_blog(pool: PgPool) {
    let blog = blog_forum(&pool, "weblog", BLOG_HOST).await;
    let thread = article(&pool, &blog, "/2024/nov/05/hidden", "Ausgeblendeter Artikel", utc(2024, 11, 5)).await;
    let user = UserBuilder::new().create(&pool).await;
    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let (status, body) = get_as(&app, &user, "/").await;
    assert_eq!(StatusCode::OK, status);
    assert!(body.contains("Ausgeblendeter Artikel"), "{body}");

    let (status, body) = get_as(&app, &user, "/2024/nov").await;
    assert_eq!(StatusCode::OK, status);
    assert!(body.contains("Ausgeblendeter Artikel"), "{body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn anonymous_article_pages_are_served_from_the_page_cache(pool: PgPool) {
    let blog = blog_forum(&pool, "weblog", BLOG_HOST).await;
    article(&pool, &blog, "/2024/nov/05/cached", "Gecachter Artikel", utc(2024, 11, 5)).await;
    let app = App::new(pool).await;

    let first = cf_fixtures::get("/2024/nov/05/cached")
        .header(header::HOST, BLOG_HOST)
        .send(&app.router)
        .await;
    let second = cf_fixtures::get("/2024/nov/05/cached")
        .header(header::HOST, BLOG_HOST)
        .send(&app.router)
        .await;

    assert_eq!(None, x_cache(&first));
    assert_eq!(Some("accept-encoding, cookie"), first.headers().get(header::VARY).and_then(|v| v.to_str().ok()));
    assert_eq!(Some("hit"), x_cache(&second));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn legacy_user_urls_redirect_to_the_forum(pool: PgPool) {
    blog_forum(&pool, "weblog", BLOG_HOST).await;
    let app = App::new(pool).await;

    let (status, location, _) = get(&app, BLOG_HOST, "/users/42").await;
    assert_eq!(StatusCode::MOVED_PERMANENTLY, status);
    assert_eq!(Some("http://localhost:4001/users/42"), location.as_deref());
}
