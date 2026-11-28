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

use std::path::PathBuf;

use axum::body::Body;
use axum::http::{Response, StatusCode, header};
use cf_domains::accounts::User;
use cf_domains::badges::BadgeType;
use cf_domains::forums::{Forum, ForumType};
use cf_domains::groups::PermissionType;
use cf_domains::live::LiveEvent;
use cf_domains::messages::MessageFormat;
use cf_domains::threads::Thread;
use cf_fixtures::{
    BadgeBuilder, BadgeUserBuilder, ForumBuilder, MessageBuilder, TagBuilder, ThreadBuilder, UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;
use tower_sessions::SessionStore;

use super::{App, NEW_THREAD_FORM};

const BLOG_HOST: &str = "blog.localhost:4001";
const BLOG: &str = "http://blog.localhost:4001";
const SLUG: &str = "/2026/nov/05/ein-artikel";

#[derive(Debug, PartialEq, sqlx::FromRow)]
struct Stored {
    subject: String,
    format: String,
    excerpt: Option<String>,
    thumbnail: Option<String>,
    thumbnail_alt: Option<String>,
    draft: bool,
}

async fn blog_forum(pool: &PgPool, standard_permission: PermissionType) -> Forum {
    ForumBuilder::new()
        .slug("weblog")
        .forum_type(ForumType::Blog)
        .host(BLOG_HOST)
        .standard_permission(standard_permission)
        .create(pool)
        .await
}

async fn draft_article(pool: &PgPool, forum: &Forum, author: &User) -> Thread {
    ThreadBuilder::new()
        .forum(forum)
        .slug(SLUG)
        .message(
            MessageBuilder::new()
                .subject("Ein Artikel")
                .user_id(author.user_id)
                .author(author.username.clone())
                .format(MessageFormat::MarkdownBlog)
                .draft(true)
                .thumbnail("alt.png")
                .content("Erster Absatz"),
        )
        .create(pool)
        .await
}

async fn moderator(pool: &PgPool) -> User {
    let user = UserBuilder::new().username("Moderator").create(pool).await;
    let badge = BadgeBuilder::new()
        .badge_type(BadgeType::ModeratorTools)
        .create(pool)
        .await;
    BadgeUserBuilder::new().user(&user).badge(&badge).create(pool).await;

    user
}

fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(20, 10)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

async fn stored(pool: &PgPool, message_id: i64) -> Stored {
    sqlx::query_as(
        "SELECT subject, format, excerpt, thumbnail, thumbnail_alt, draft FROM messages WHERE message_id = $1",
    )
    .bind(message_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn thumbnail_path(app: &App, message_id: i64, file_name: &str) -> PathBuf {
    app.state
        .config
        .thumbnail_dir
        .join(message_id.to_string())
        .join(file_name)
}

async fn get_as(app: &App, user: &User, path: &str) -> StatusCode {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::get(path)
        .header(header::HOST, BLOG_HOST)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
        .status()
}

async fn post_as(app: &App, user: &User, path: &str, fields: &[(&str, &str)], image: &[u8]) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::post(path)
        .header(header::HOST, BLOG_HOST)
        .cookie(super::session_cookie(session))
        .cookie(super::form_cookie(&app.state.config, NEW_THREAD_FORM, 10))
        .multipart_form(fields, &[("thumbnail", "bild.png", image)])
        .send(&app.router)
        .await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn writers_create_articles_with_thumbnail(pool: PgPool) {
    let blog = blog_forum(&pool, PermissionType::KnownWrite).await;
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().username("Autorin").create(&pool).await;
    TagBuilder::new().tag_name("css").slug("css").create(&pool).await;

    let fields = [
        ("subject", "Ein neuer Artikel"),
        ("content", "<p>Roh-HTML</p>\n\nText"),
        ("excerpt", "Kurz gesagt"),
        ("thumbnail_alt", "Ein Bild"),
        ("tags", "css"),
        ("draft", "true"),
    ];
    let mut events = app.state.live.subscribe();
    let response = post_as(&app, &user, "/new", &fields, &png()).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert!(events.try_recv().is_err(), "drafts must not be announced");
    let location = super::location(&response).unwrap().to_owned();
    let slug = location.strip_prefix(BLOG).unwrap();
    let day = slug.split('/').nth(3).unwrap();
    assert_eq!(2, day.len(), "{slug}");
    assert!(slug.ends_with("/ein-neuer-artikel"), "{slug}");

    let (message_id, stored_slug): (i64, String) =
        sqlx::query_as("SELECT message_id, slug FROM threads WHERE forum_id = $1")
            .bind(blog.forum_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let article = stored(&pool, message_id).await;
    let file_name = article.thumbnail.clone().unwrap();

    assert_eq!(
        Stored {
            subject: "Ein neuer Artikel".to_owned(),
            format: "markdown-blog".to_owned(),
            excerpt: Some("Kurz gesagt".to_owned()),
            thumbnail: Some(file_name.clone()),
            thumbnail_alt: Some("Ein Bild".to_owned()),
            draft: true,
        },
        article
    );
    assert_eq!(slug, stored_slug);
    assert_eq!(png(), std::fs::read(thumbnail_path(&app, message_id, &file_name)).unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn articles_need_write_access(pool: PgPool) {
    blog_forum(&pool, PermissionType::Read).await;
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;

    assert_eq!(StatusCode::FORBIDDEN, get_as(&app, &user, "/new").await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn authors_and_moderators_edit_articles(pool: PgPool) {
    let blog = blog_forum(&pool, PermissionType::Write).await;
    let app = App::new(pool.clone()).await;
    let author = UserBuilder::new().username("Autorin").create(&pool).await;
    let stranger = UserBuilder::new().username("Fremder").create(&pool).await;
    let thread = draft_article(&pool, &blog, &author).await;
    let edit = format!("{SLUG}/edit");

    assert_eq!(StatusCode::NOT_FOUND, get_as(&app, &stranger, &edit).await);
    let as_admin = format!("{edit}?view_all=yes");
    assert_eq!(StatusCode::OK, get_as(&app, &moderator(&pool).await, &as_admin).await);

    let old_thumbnail = thumbnail_path(&app, thread.message_id, "alt.png");
    std::fs::create_dir_all(old_thumbnail.parent().unwrap()).unwrap();
    std::fs::write(&old_thumbnail, png()).unwrap();

    TagBuilder::new().tag_name("css").slug("css").create(&pool).await;

    let fields = [
        ("subject", "Ein geänderter Artikel"),
        ("content", "Neuer Text"),
        ("tags", "css"),
    ];
    let mut events = app.state.live.subscribe();
    let response = post_as(&app, &author, &edit, &fields, &png()).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(format!("{BLOG}{SLUG}").as_str()), super::location(&response));

    let event = events.try_recv().expect("publishing must be announced");
    assert!(
        matches!(*event, LiveEvent::MessageCreated { message_id, new_thread: true, .. } if message_id == thread.message_id),
        "{event:?}"
    );

    let article = stored(&pool, thread.message_id).await;
    assert_eq!("Ein geänderter Artikel", article.subject);
    assert!(!article.draft);
    assert!(!old_thumbnail.exists());
    assert!(thumbnail_path(&app, thread.message_id, &article.thumbnail.unwrap()).exists());

    let (versions, notifications): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM message_versions WHERE message_id = $1), (SELECT COUNT(*) FROM jobs WHERE \
         job_name = 'NotifyNewThreadJob')",
    )
    .bind(thread.message_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((1, 1), (versions, notifications));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn login_returns_to_the_blog(pool: PgPool) {
    blog_forum(&pool, PermissionType::Write).await;
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("secret")
        .create(&pool)
        .await;

    let blog_url = format!("{BLOG}{SLUG}");

    for (return_to, expected) in [
        (blog_url.as_str(), blog_url.as_str()),
        ("https://evil.example/", "http://localhost:4001/"),
    ] {
        let response = cf_fixtures::post("/login")
            .form(&[("login", "luke"), ("password", "secret"), ("return_to", return_to)])
            .send(&app.router)
            .await;

        assert_eq!(Some(expected), super::location(&response), "{return_to}");
    }

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get(&format!("/login?return_to={blog_url}"))
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(Some(blog_url.as_str()), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn logout_works_on_the_blog_host(pool: PgPool) {
    blog_forum(&pool, PermissionType::Write).await;
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let session = super::logged_in_session(&app.store, &user).await;

    let response = cf_fixtures::post("/logout")
        .header(header::HOST, BLOG_HOST)
        .header("sec-fetch-site", "same-origin")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(Some(format!("{BLOG}/").as_str()), super::location(&response));
    assert!(app.store.load(&session).await.unwrap().is_none());
}
