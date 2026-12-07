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

use axum::body::Body;
use axum::http::{Response, StatusCode};
use cf_domains::accounts::User;
use cf_domains::forums::Forum;
use cf_domains::groups::AccessLevel;
use cf_domains::messages::{Message, MessageFormat};
use cf_fixtures::{
    ForumBuilder, MessageBuilder, MessageTagBuilder, SettingsBuilder, TagBuilder, ThreadBuilder, UserBuilder,
};
use pretty_assertions::assert_eq;
use serde_json::json;
use sqlx::PgPool;

use super::App;

const SLUG: &str = "/2024/nov/22/bearbeiten";

#[derive(Debug, PartialEq, Eq, sqlx::FromRow)]
struct Stored {
    author: String,
    subject: String,
    content: String,
    format: String,
    edit_author: Option<String>,
}

#[derive(Debug, PartialEq, Eq, sqlx::FromRow)]
struct Version {
    subject: String,
    content: String,
    author: String,
}

struct Setup {
    forum: Forum,
    owner: User,
    message: Message,
}

async fn setup(pool: &PgPool) -> Setup {
    let forum = ForumBuilder::new()
        .slug("self")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(pool)
        .await;
    let owner = UserBuilder::new().username("Rolf B").create(pool).await;

    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .message(MessageBuilder::new().subject("Flexbox zentrieren"))
        .create(pool)
        .await;

    let message = MessageBuilder::new()
        .thread(&thread)
        .user_id(owner.user_id)
        .author("Rolf B")
        .subject("Flexbox zentrieren")
        .content("alter Text")
        .format(MessageFormat::Cforum)
        .create(pool)
        .await;

    let tag = TagBuilder::new().tag_name("css").slug("css").create(pool).await;
    MessageTagBuilder::new().message(&message).tag(&tag).create(pool).await;

    Setup { forum, owner, message }
}

fn path(setup: &Setup, action: &str) -> String {
    format!("/{}{SLUG}/{}/{action}", setup.forum.slug, setup.message.message_id)
}

fn form(author: &'static str) -> Vec<(&'static str, &'static str)> {
    vec![
        ("subject", "Flexbox zentrieren"),
        ("author", author),
        ("content", "neuer Text mit mehr Inhalt"),
        ("tags", "css"),
    ]
}

async fn request(app: &App, path: &str, user: &User, form: Option<&[(&str, &str)]>) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;

    let request = match form {
        Some(form) => cf_fixtures::post(path).form(form),
        None => cf_fixtures::get(path),
    };

    request.cookie(super::session_cookie(session)).send(&app.router).await
}

async fn stored(pool: &PgPool, message: &Message) -> Stored {
    sqlx::query_as("SELECT author, subject, content, format, edit_author FROM messages WHERE message_id = $1")
        .bind(message.message_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn versions(pool: &PgPool, message: &Message) -> Vec<Version> {
    sqlx::query_as("SELECT subject, content, author FROM message_versions WHERE message_id = $1")
        .bind(message.message_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn owners_edit_their_messages_and_keep_the_old_version(pool: PgPool) {
    let setup = setup(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = request(&app, &path(&setup, "edit"), &setup.owner, Some(&form("Jemand anderes"))).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    assert_eq!(
        Stored {
            author: "Rolf B".to_owned(),
            subject: "Flexbox zentrieren".to_owned(),
            content: "neuer Text mit mehr Inhalt".to_owned(),
            format: "markdown".to_owned(),
            edit_author: Some("Rolf B".to_owned()),
        },
        stored(&pool, &setup.message).await
    );

    assert_eq!(
        vec![Version {
            subject: "Flexbox zentrieren".to_owned(),
            content: "alter Text".to_owned(),
            author: "Rolf B".to_owned(),
        }],
        versions(&pool, &setup.message).await
    );

    let body = super::body_text(request(&app, &path(&setup, "versions"), &setup.owner, None).await).await;
    assert!(body.contains("<del><span class=\"visually-hidden\">[entfernt: </span>alter"), "diff missing in {body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn strangers_may_not_edit(pool: PgPool) {
    let setup = setup(&pool).await;
    let stranger = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = request(&app, &path(&setup, "edit"), &stranger, None).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());

    let response = request(&app, &path(&setup, "edit"), &stranger, Some(&form("Rolf B"))).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!("alter Text", stored(&pool, &setup.message).await.content);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_change_the_author(pool: PgPool) {
    let setup = setup(&pool).await;
    let moderator = super::moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = request(&app, &path(&setup, "edit"), &moderator, Some(&form("Rolf"))).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let stored = stored(&pool, &setup.message).await;
    assert_eq!("Rolf", stored.author);
    assert_eq!(Some("Moderator".to_owned()), stored.edit_author);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admins_delete_previous_versions(pool: PgPool) {
    let setup = setup(&pool).await;
    let admin = UserBuilder::new().username("Admin").admin(true).create(&pool).await;
    let app = App::new(pool.clone()).await;

    request(&app, &path(&setup, "edit"), &admin, Some(&form("Rolf B"))).await;

    let mut second = form("Rolf B");
    second.retain(|(name, _)| *name != "content");
    second.push(("content", "dritter Text mit mehr Inhalt"));
    second.push(("delete_previous_versions", "true"));

    let response = request(&app, &path(&setup, "edit"), &admin, Some(&second)).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    assert_eq!(Vec::<Version>::new(), versions(&pool, &setup.message).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn filled_honeypots_do_not_save(pool: PgPool) {
    let setup = setup(&pool).await;
    let app = App::new(pool.clone()).await;

    let mut spam = form("Rolf B");
    spam.push(("website", "https://example.com"));

    let response = request(&app, &path(&setup, "edit"), &setup.owner, Some(&spam)).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!("alter Text", stored(&pool, &setup.message).await.content);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn versions_of_deleted_messages_are_not_found(pool: PgPool) {
    let setup = setup(&pool).await;
    let deleted = MessageBuilder::new()
        .parent(&setup.message)
        .deleted(true)
        .edit_author("Rolf B")
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let path = format!("/{}{SLUG}/{}/versions", setup.forum.slug, deleted.message_id);
    let response = request(&app, &path, &setup.owner, None).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn edits_keep_the_markdown_blog_format(pool: PgPool) {
    let setup = setup(&pool).await;
    let message = MessageBuilder::new()
        .parent(&setup.message)
        .user_id(setup.owner.user_id)
        .author("Rolf B")
        .subject("Flexbox zentrieren")
        .content("<b>alter</b> Text")
        .format(MessageFormat::MarkdownBlog)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let path = format!("/{}{SLUG}/{}/edit", setup.forum.slug, message.message_id);
    let response = request(&app, &path, &setup.owner, Some(&form("Rolf B"))).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let stored = stored(&pool, &message).await;
    assert_eq!("neuer Text mit mehr Inhalt", stored.content);
    assert_eq!("markdown-blog", stored.format);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_settings_apply_in_the_all_view(pool: PgPool) {
    let setup = setup(&pool).await;
    SettingsBuilder::new()
        .forum_id(setup.forum.forum_id)
        .raw_options(json!({ "editing_enabled": "no" }))
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let path = format!("/all{SLUG}/{}/edit", setup.message.message_id);
    let response = request(&app, &path, &setup.owner, Some(&form("Rolf B"))).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!("alter Text", stored(&pool, &setup.message).await.content);
}
