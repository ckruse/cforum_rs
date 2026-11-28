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
use axum::http::{Response, StatusCode, header};
use cf_domains::accounts::User;
use cf_domains::badges::BadgeType;
use cf_domains::forums::{Forum, ForumType};
use cf_domains::groups::PermissionType;
use cf_domains::messages::{Message, MessageFormat};
use cf_domains::threads::Thread;
use cf_fixtures::{
    BadgeBuilder, BadgeUserBuilder, ForumBuilder, MessageBuilder, TagBuilder, ThreadBuilder, UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, NEW_ANSWER_FORM};

const BLOG_HOST: &str = "blog.localhost:4001";
const BLOG: &str = "http://blog.localhost:4001";
const SLUG: &str = "/2026/nov/05/ein-artikel";
const CONTENT: &str = "Ein sehr hilfreicher Artikel, danke!";

struct Setup {
    thread: Thread,
    comment: Message,
}

async fn setup(pool: &PgPool, archived: bool, commenter: Option<&User>) -> Setup {
    let forum: Forum = ForumBuilder::new()
        .slug("weblog")
        .forum_type(ForumType::Blog)
        .host(BLOG_HOST)
        .standard_permission(PermissionType::Write)
        .create(pool)
        .await;

    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .archived(archived)
        .message(
            MessageBuilder::new()
                .subject("Ein Artikel")
                .format(MessageFormat::MarkdownBlog)
                .content("Erster Absatz"),
        )
        .create(pool)
        .await;

    let mut comment = MessageBuilder::new().thread(&thread).subject("Ein Artikel");

    if let Some(user) = commenter {
        comment = comment.user_id(user.user_id).author(user.username.clone());
    }

    let comment = comment.create(pool).await;

    TagBuilder::new().tag_name("css").slug("css").create(pool).await;

    Setup { thread, comment }
}

async fn badged(pool: &PgPool, username: &str, badge_type: BadgeType) -> User {
    let user = UserBuilder::new().username(username).score(10).create(pool).await;
    let badge = BadgeBuilder::new().badge_type(badge_type).create(pool).await;
    BadgeUserBuilder::new().user(&user).badge(&badge).create(pool).await;

    user
}

fn comment_form() -> Vec<(&'static str, &'static str)> {
    vec![
        ("subject", "Ein Artikel"),
        ("author", "Jörg Müller"),
        ("content", CONTENT),
        ("tags", "css"),
    ]
}

async fn post(app: &App, user: Option<&User>, path: &str, form: &[(&str, &str)]) -> Response<Body> {
    let mut request = cf_fixtures::post(path)
        .header(header::HOST, BLOG_HOST)
        .cookie(super::form_cookie(&app.state.config, NEW_ANSWER_FORM, 10))
        .form(form);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    request.send(&app.router).await
}

async fn get(app: &App, user: Option<&User>, path: &str) -> Response<Body> {
    let mut request = cf_fixtures::get(path).header(header::HOST, BLOG_HOST);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    request.send(&app.router).await
}

async fn stored(pool: &PgPool, message_id: i64) -> (Option<i64>, String, String) {
    sqlx::query_as("SELECT parent_id, format, content FROM messages WHERE message_id = $1")
        .bind(message_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn newest_message_id(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT MAX(message_id) FROM messages")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn comments_are_written_on_the_blog_host(pool: PgPool) {
    let setup = setup(&pool, false, None).await;
    let app = App::new(pool.clone()).await;
    let root = setup.thread.message_id;

    let page = get(&app, None, SLUG).await;
    assert!(
        super::body_text(page)
            .await
            .contains(&format!("{BLOG}{SLUG}/{root}/new"))
    );

    let response = post(&app, None, &format!("{SLUG}/{root}/new"), &comment_form()).await;
    let comment = newest_message_id(&pool).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(format!("{BLOG}{SLUG}#m{comment}").as_str()), super::location(&response));
    assert_eq!((Some(root), "markdown".to_owned(), CONTENT.to_owned()), stored(&pool, comment).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn archived_articles_take_no_comments(pool: PgPool) {
    let setup = setup(&pool, true, None).await;
    let app = App::new(pool.clone()).await;
    let root = setup.thread.message_id;

    let response = post(&app, None, &format!("{SLUG}/{root}/new"), &comment_form()).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn authors_edit_their_comments_on_the_blog_host(pool: PgPool) {
    let author = UserBuilder::new().username("Kommentatorin").create(&pool).await;
    let setup = setup(&pool, false, Some(&author)).await;
    let app = App::new(pool.clone()).await;
    let comment = setup.comment.message_id;

    let response = post(&app, Some(&author), &format!("{SLUG}/{comment}/edit"), &comment_form()).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(format!("{BLOG}{SLUG}#m{comment}").as_str()), super::location(&response));
    assert_eq!(CONTENT, stored(&pool, comment).await.2);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn comments_are_voted_on_the_blog_host(pool: PgPool) {
    let setup = setup(&pool, false, None).await;
    let voter = badged(&pool, "Wählerin", BadgeType::Upvote).await;
    let app = App::new(pool.clone()).await;
    let comment = setup.comment.message_id;
    let upvote = format!("{SLUG}/{comment}/upvote");

    let page = super::body_text(get(&app, Some(&voter), SLUG).await).await;
    assert!(page.contains(&format!("{BLOG}{upvote}")));

    let response = post(&app, Some(&voter), &upvote, &[]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(format!("{BLOG}{SLUG}#m{comment}").as_str()), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_delete_comments_on_the_blog_host(pool: PgPool) {
    let setup = setup(&pool, false, None).await;
    let moderator = badged(&pool, "Moderator", BadgeType::ModeratorTools).await;
    let app = App::new(pool.clone()).await;
    let comment = setup.comment.message_id;
    let form = [("reason", "custom"), ("custom_reason", "Doppelpost")];

    let response = post(&app, Some(&moderator), &format!("{SLUG}/{comment}/delete"), &form).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(format!("{BLOG}{SLUG}#m{comment}").as_str()), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn preview_works_on_the_blog_host(pool: PgPool) {
    setup(&pool, false, None).await;
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/api/preview")
        .header(header::HOST, BLOG_HOST)
        .json(&serde_json::json!({ "content": "Hallo *Welt*", "kind": "posting" }))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body: serde_json::Value = serde_json::from_str(&super::body_text(response).await).unwrap();
    assert!(body["html"].as_str().unwrap().contains("<em>Welt</em>"));
}
