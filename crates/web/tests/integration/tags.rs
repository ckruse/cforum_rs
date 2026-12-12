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
use cf_domains::badges::BadgeType;
use cf_domains::forums::Forum;
use cf_domains::groups::AccessLevel;
use cf_domains::tags::{self, Tag, synonyms};
use cf_domains::threads::Thread;
use cf_fixtures::{
    BadgeBuilder, BadgeUserBuilder, ForumBuilder, MessageBuilder, MessageTagBuilder, TagBuilder, ThreadBuilder,
    UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, robots, x_cache};

const SLUG: &str = "/2024/nov/20/tags";

async fn forum(pool: &PgPool) -> Forum {
    ForumBuilder::new()
        .slug("self")
        .name("SELFHTML")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(pool)
        .await
}

async fn thread(pool: &PgPool, forum: &Forum, subject: &str, archived: bool) -> Thread {
    ThreadBuilder::new()
        .forum(forum)
        .slug(SLUG)
        .archived(archived)
        .message(MessageBuilder::new().subject(subject))
        .create(pool)
        .await
}

async fn tagged(pool: &PgPool, tag: &Tag, thread: &Thread) {
    MessageTagBuilder::new()
        .tag(tag)
        .message_id(thread.message_id)
        .create(pool)
        .await;
}

async fn user_with_badge(pool: &PgPool, badge_type: BadgeType) -> User {
    let user = UserBuilder::new().create(pool).await;
    let badge = BadgeBuilder::new().badge_type(badge_type).create(pool).await;
    BadgeUserBuilder::new().user(&user).badge(&badge).create(pool).await;

    user
}

async fn get(app: &App, path: &str, user: Option<&User>) -> Response<Body> {
    let mut request = cf_fixtures::get(path);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    request.send(&app.router).await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_lists_visible_messages_and_related_tags(pool: PgPool) {
    let forum = forum(&pool).await;
    let app = App::new(pool.clone()).await;
    let css = TagBuilder::new().tag_name("CSS").slug("css").create(&pool).await;
    let flexbox = TagBuilder::new()
        .tag_name("Flexbox")
        .slug("flexbox")
        .create(&pool)
        .await;
    let visible = thread(&pool, &forum, "Zentrieren mit Flexbox", false).await;

    tagged(&pool, &css, &visible).await;
    tagged(&pool, &flexbox, &visible).await;

    let index = super::body_text(get(&app, "/tags", None).await).await;
    assert!(index.contains("href=\"http://localhost:4001/tags/css\""));

    let response = get(&app, "/tags/css", None).await;
    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("Zentrieren mit Flexbox"));
    assert!(body.contains("class=\"cf-message-header"));
    assert!(body.contains("class=\"cf-thread-forum-plate\""));
    assert!(body.contains("Häufig zusammen mit"));
    assert!(body.contains("/tags/css/feed.atom"));

    let response = get(&app, "/tags/css?p=2", None).await;
    assert_eq!(StatusCode::PERMANENT_REDIRECT, response.status());
    assert_eq!("http://localhost:4001/tags/css", response.headers()["location"]);

    let response = get(&app, &format!("/tags/css?before={}", visible.message_id), None).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());

    let response = get(&app, "/tags/unknown", None).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("<title>Seite konnte nicht gefunden werden – SELFHTML Forum</title>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn maintenance_needs_rights(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let tag = TagBuilder::new().tag_name("css").create(&pool).await;
    let creator = user_with_badge(&pool, BadgeType::CreateTag).await;

    let new_link = "href=\"http://localhost:4001/tags/new\"";
    assert!(
        super::body_text(get(&app, "/tags", Some(&creator)).await)
            .await
            .contains(new_link)
    );
    assert!(
        !super::body_text(get(&app, "/tags", None).await)
            .await
            .contains(new_link)
    );

    assert_eq!(StatusCode::OK, get(&app, "/tags/new", Some(&creator)).await.status());
    assert_eq!(StatusCode::FORBIDDEN, get(&app, "/tags/css/edit", Some(&creator)).await.status());
    assert_eq!(StatusCode::FORBIDDEN, get(&app, "/tags/css/synonyms/new", Some(&creator)).await.status());

    let response = super::post_as(&app, &creator, "/tags/css/delete", &[("confirmed", "1")]).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert!(tags::get_tag_by_id(tag.tag_id, &pool).await.unwrap().is_some());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_and_update(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    TagBuilder::new().tag_name("css").create(&pool).await;

    let response =
        super::post_as(&app, &admin, "/tags", &[("tag_name", "CSS"), ("suggest", "false"), ("suggest", "true")]).await;
    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert!(super::body_text(response).await.contains("ist bereits vergeben"));

    let response = super::post_as(&app, &admin, "/tags", &[("tag_name", "HTML 5"), ("suggest", "false")]).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/tags/html-5"), super::location(&response));

    let created = tags::get_tag_by_slug("html-5", &pool).await.unwrap().unwrap();
    assert!(!created.suggest);

    let response = super::post_as(
        &app,
        &admin,
        "/tags/html-5/edit",
        &[("tag_name", "HTML5"), ("suggest", "false"), ("suggest", "true")],
    )
    .await;
    assert_eq!(Some("http://localhost:4001/tags/html5"), super::location(&response));

    let updated = tags::get_tag_by_id(created.tag_id, &pool).await.unwrap().unwrap();
    assert_eq!(("HTML5", true), (updated.tag_name.as_str(), updated.suggest));

    let audits: Vec<(String, Option<i64>, Option<String>)> = sqlx::query_as(
        r#"
        SELECT act, user_id, contents->>'tag_name'
        FROM auditing
        WHERE relation = 'tags' AND relid = $1
        ORDER BY auditing_id
        "#,
    )
    .bind(created.tag_id)
    .fetch_all(&pool)
    .await
    .unwrap();

    let expected = vec![
        ("create".to_owned(), Some(admin.user_id), Some("HTML 5".to_owned())),
        ("update".to_owned(), Some(admin.user_id), Some("HTML5".to_owned())),
    ];
    assert_eq!(expected, audits);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn merge_and_delete(pool: PgPool) {
    let forum = forum(&pool).await;
    let app = App::new(pool.clone()).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let html = TagBuilder::new().tag_name("html").create(&pool).await;
    let html5 = TagBuilder::new().tag_name("html5").create(&pool).await;
    tagged(&pool, &html5, &thread(&pool, &forum, "Semantik", false).await).await;

    let response =
        super::post_as(&app, &admin, "/tags/html5/merge", &[("existing_tag_id", &html5.tag_id.to_string())]).await;
    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let response =
        super::post_as(&app, &admin, "/tags/html5/merge", &[("existing_tag_id", &html.tag_id.to_string())]).await;
    assert_eq!(Some("http://localhost:4001/tags/html"), super::location(&response));
    assert_eq!(StatusCode::NOT_FOUND, get(&app, "/tags/html5", None).await.status());

    let merged: Vec<i64> =
        sqlx::query_scalar("SELECT relid FROM auditing WHERE relation = 'tags' AND act = 'merge' ORDER BY auditing_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(vec![html5.tag_id, html.tag_id], merged);

    let response = super::post_as(&app, &admin, "/tags/html/delete", &[]).await;
    assert_eq!(StatusCode::OK, response.status());
    assert!(
        super::body_text(response)
            .await
            .contains("von 1 Beiträgen entfernt, 1 Synonyme")
    );

    let response = super::post_as(&app, &admin, "/tags/html/delete", &[("confirmed", "1")]).await;
    assert_eq!(Some("http://localhost:4001/tags"), super::location(&response));
    assert_eq!(None, tags::get_tag_by_id(html.tag_id, &pool).await.unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn synonyms_can_be_maintained_with_badge(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = user_with_badge(&pool, BadgeType::CreateTagSynonym).await;
    let html = TagBuilder::new().tag_name("html").create(&pool).await;
    TagBuilder::new().tag_name("css").create(&pool).await;

    let response = super::post_as(&app, &user, "/tags/html/synonyms/new", &[("synonym", "CSS")]).await;
    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let response = super::post_as(&app, &user, "/tags/html/synonyms/new", &[("synonym", "Hypertext")]).await;
    assert_eq!(Some("http://localhost:4001/tags/html"), super::location(&response));

    let synonym = synonyms::list_synonyms(html.tag_id, &pool).await.unwrap().remove(0);
    let path = format!("/tags/html/synonyms/{}/edit", synonym.tag_synonym_id);
    super::post_as(&app, &user, &path, &[("synonym", "HyperText Markup")]).await;

    let names = synonyms::list_synonyms(html.tag_id, &pool)
        .await
        .unwrap()
        .into_iter()
        .map(|synonym| synonym.synonym)
        .collect::<Vec<_>>();
    assert_eq!(vec!["HyperText Markup".to_owned()], names);

    let path = format!("/tags/html/synonyms/{}/delete", synonym.tag_synonym_id);
    let response = super::post_as(&app, &user, &path, &[("confirmed", "1")]).await;
    assert_eq!(Some("http://localhost:4001/tags/html"), super::location(&response));
    assert!(synonyms::list_synonyms(html.tag_id, &pool).await.unwrap().is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn retag_needs_badge_and_open_thread(pool: PgPool) {
    let forum = forum(&pool).await;
    let app = App::new(pool.clone()).await;
    let user = user_with_badge(&pool, BadgeType::Retag).await;
    let css = TagBuilder::new().tag_name("css").create(&pool).await;
    TagBuilder::new().tag_name("html").create(&pool).await;

    let open = thread(&pool, &forum, "Offen", false).await;
    tagged(&pool, &css, &open).await;
    let path = format!("/self{SLUG}/{}/retag", open.message_id);

    let response = super::post_as(&app, &user, &path, &[("tags", "unbekannt")]).await;
    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert!(
        super::body_text(response)
            .await
            .contains("Folgende Tags sind unbekannt: unbekannt")
    );

    let response = super::post_as(&app, &user, &path, &[("tags", "HTML"), ("tags", "")]).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let names = tags::list_for_messages(&[open.message_id], &pool)
        .await
        .unwrap()
        .remove(&open.message_id)
        .unwrap_or_default()
        .into_iter()
        .map(|tag| tag.tag_name)
        .collect::<Vec<_>>();
    assert_eq!(vec!["html".to_owned()], names);

    let archived = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/20/archiv")
        .archived(true)
        .create(&pool)
        .await;
    let path = format!("/self/2024/nov/20/archiv/{}/retag", archived.message_id);
    assert_eq!(StatusCode::FORBIDDEN, get(&app, &path, Some(&user)).await.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn sorted_index_is_noindex(pool: PgPool) {
    let app = App::new(pool).await;

    let plain = cf_fixtures::get("/tags").send(&app.router).await;
    assert_eq!(StatusCode::OK, plain.status());
    assert_eq!(None, robots(&plain));

    for _ in 0..2 {
        let sorted = cf_fixtures::get("/tags?sort=count").send(&app.router).await;

        assert_eq!(StatusCode::OK, sorted.status());
        assert_eq!(None, x_cache(&sorted));
        assert_eq!(Some("noindex, follow"), robots(&sorted));
    }
}
