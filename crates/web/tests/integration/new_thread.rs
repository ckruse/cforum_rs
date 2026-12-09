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
use cf_domains::forums::{Forum, ForumType};
use cf_domains::groups::AccessLevel;
use cf_domains::threads::Thread;
use cf_domains::threads::slug::thread_slug;
use cf_fixtures::{
    BadgeBuilder, BadgeUserBuilder, ForumBuilder, GroupBuilder, GroupUserBuilder, OptionsBuilder, PermissionBuilder,
    SettingsBuilder, TagBuilder, TagSynonymBuilder, UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, NEW_THREAD_FORM};

const SUBJECT: &str = "Eine Frage zu CSS";
const CONTENT: &str = "Wie zentriere ich ein Element mit Flexbox?";

#[derive(Debug, sqlx::FromRow)]
struct StoredMessage {
    message_id: i64,
    thread_id: i64,
    forum_id: i64,
    user_id: Option<i64>,
    uuid: Option<String>,
    author: String,
    email: Option<String>,
    homepage: Option<String>,
    subject: String,
    content: String,
    flags: serde_json::Value,
}

async fn forum(pool: &PgPool, slug: &str, permission: AccessLevel) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .guest_access(permission)
        .user_access(permission)
        .create(pool)
        .await
}

async fn writable_forum(pool: &PgPool, slug: &str) -> Forum {
    forum(pool, slug, AccessLevel::Write).await
}

async fn tag(pool: &PgPool, name: &str) {
    TagBuilder::new().tag_name(name).slug(name).create(pool).await;
}

fn thread_form<'a>(tags: &[&'a str]) -> Vec<(&'static str, &'a str)> {
    let mut form = vec![("subject", SUBJECT), ("author", "Hans Hase"), ("content", CONTENT)];
    form.extend(tags.iter().map(|tag| ("tags", *tag)));
    form
}

fn with<'a>(
    mut form: Vec<(&'static str, &'a str)>,
    field: &'static str,
    value: &'a str,
) -> Vec<(&'static str, &'a str)> {
    form.retain(|(name, _)| *name != field);
    form.push((field, value));
    form
}

async fn post_thread(app: &App, path: &str, user: Option<&User>, form: &[(&str, &str)]) -> Response<Body> {
    let mut request = cf_fixtures::post(path)
        .cookie(super::form_cookie(&app.state.config, NEW_THREAD_FORM, 10))
        .form(form);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    request.send(&app.router).await
}

async fn messages(pool: &PgPool) -> Vec<StoredMessage> {
    sqlx::query_as(
        r#"
        SELECT message_id, thread_id, forum_id, user_id, uuid, author, email, homepage, subject, content, flags
        FROM messages
        ORDER BY message_id
        "#,
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn thread(pool: &PgPool, thread_id: i64) -> Thread {
    sqlx::query_as("SELECT * FROM threads WHERE thread_id = $1")
        .bind(thread_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn tag_names(pool: &PgPool, message_id: i64) -> Vec<String> {
    sqlx::query_scalar(
        r#"
        SELECT t.tag_name
        FROM messages_tags mt
        INNER JOIN tags t USING (tag_id)
        WHERE mt.message_id = $1
        ORDER BY t.tag_name
        "#,
    )
    .bind(message_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn subscriptions(pool: &PgPool, user_id: i64) -> Vec<i64> {
    sqlx::query_scalar("SELECT message_id::bigint FROM subscriptions WHERE user_id = $1")
        .bind(user_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn assert_rejected(response: Response<Body>, expected: &str) {
    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains(expected), "missing {expected:?} in {body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn wiki_links_prefill_the_form(pool: PgPool) {
    writable_forum(&pool, "self").await;
    let app = App::new(pool).await;

    let response = cf_fixtures::get(
        "/self/new?message%5Bproblematic_site%5D=https%3A%2F%2Fwiki.selfhtml.org%2Fwiki%2FBeispiel%\
         253ASVG-Anwendung-text-3.html&message%5Bsubject%5D=Frage+zum+Wiki-Artikel+%E2%80%9EBeispiel%\
         3ASVG-Anwendung-text-3.html%E2%80%9C&message%5Btags%5D%5B%5D=frage+zum+wiki",
    )
    .send(&app.router)
    .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("Frage zum Wiki-Artikel „Beispiel:SVG-Anwendung-text-3.html“"));
    assert!(body.contains("https://wiki.selfhtml.org/wiki/Beispiel%3ASVG-Anwendung-text-3.html"));
    assert!(body.contains(r#"value="frage zum wiki""#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn anonymous_users_create_threads(pool: PgPool) {
    let forum = writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    tag(&pool, "flexbox").await;
    let app = App::new(pool.clone()).await;

    let form = thread_form(&["CSS", "flexbox"]);
    let form = with(form, "email", "hans@example.org");
    let form = with(form, "homepage", "https://example.org/");
    let response = post_thread(&app, "/self/new", None, &form).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let messages = messages(&pool).await;
    assert_eq!(1, messages.len());

    let message = &messages[0];
    let thread = thread(&pool, message.thread_id).await;
    let expected = cf_domains::paths::message_url(&app.state.config, Some(&forum), &thread, message.message_id);

    assert_eq!(Some(expected.as_str()), super::location(&response));
    assert_eq!(Some(serde_json::json!("Thread erfolgreich erstellt.")), super::flash(&app.store, &response).await);
    assert!(super::set_cookie(&response, "cforum_user").is_none());

    assert_eq!(thread_slug(jiff::Timestamp::now(), SUBJECT, 0), thread.slug);
    assert_eq!(forum.forum_id, thread.forum_id);
    assert_eq!(message.message_id, thread.message_id);
    assert_eq!(forum.forum_id, message.forum_id);
    assert_eq!(None, message.user_id);
    assert!(message.uuid.is_some());
    assert_eq!("Hans Hase", message.author);
    assert_eq!(SUBJECT, message.subject);
    assert_eq!(CONTENT, message.content);
    assert_eq!(Some("hans@example.org"), message.email.as_deref());
    assert_eq!(Some("https://example.org/"), message.homepage.as_deref());
    assert_eq!(vec!["css", "flexbox"], tag_names(&pool, message.message_id).await);

    let jobs: Vec<(String, serde_json::Value)> = sqlx::query_as("SELECT job_name, payload FROM jobs ORDER BY job_name")
        .fetch_all(&pool)
        .await
        .unwrap();
    let payload = serde_json::json!({ "message_id": message.message_id });

    assert_eq!(
        vec![
            ("IndexMessageImagesJob".to_owned(), payload.clone()),
            ("IndexMessageJob".to_owned(), payload.clone()),
            ("NotifyNewThreadJob".to_owned(), payload)
        ],
        jobs
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn saving_the_identity_sets_cookies(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let app = App::new(pool.clone()).await;

    let form = with(thread_form(&["css"]), "save_identity", "true");
    let form = with(form, "author", "Jörg Müller");
    let form = with(form, "email", "joerg@example.org");
    let response = post_thread(&app, "/self/new", None, &form).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let uuid = super::set_cookie(&response, "cforum_user").expect("uuid cookie");
    let author = super::set_cookie(&response, "cforum_author").expect("author cookie");
    let email = super::set_cookie(&response, "cforum_email").expect("email cookie");

    assert_eq!(messages(&pool).await[0].uuid.as_deref(), Some(uuid.value()));
    assert_eq!("J%C3%B6rg%20M%C3%BCller", author.value());
    assert_eq!("joerg@example.org", email.value());
    assert!(super::set_cookie(&response, "cforum_homepage").is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn anonymous_users_reuse_their_uuid(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let app = App::new(pool.clone()).await;

    let response = cf_fixtures::post("/self/new")
        .cookie(super::form_cookie(&app.state.config, NEW_THREAD_FORM, 10))
        .cookie("cforum_user=5f0c9a7e-1b2d-4c3e-8f4a-6b7c8d9e0f1a")
        .form(&thread_form(&["css"]))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("5f0c9a7e-1b2d-4c3e-8f4a-6b7c8d9e0f1a"), messages(&pool).await[0].uuid.as_deref());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn signed_in_users_post_with_their_username_and_get_subscribed(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let user = UserBuilder::new().username("Rolf B").create(&pool).await;
    let app = App::new(pool.clone()).await;

    let form = with(thread_form(&["css"]), "author", "Jemand anderes");
    let response = post_thread(&app, "/self/new", Some(&user), &form).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let message = &messages(&pool).await[0];
    assert_eq!(Some(user.user_id), message.user_id);
    assert_eq!(None, message.uuid);
    assert_eq!("Rolf B", message.author);
    assert_eq!(vec![message.message_id], subscriptions(&pool, user.user_id).await);
    assert!(super::set_cookie(&response, "cforum_author").is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn invalid_input_is_rejected(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    UserBuilder::new().username("Rolf B").create(&pool).await;
    let app = App::new(pool.clone()).await;

    let cases = [
        (with(thread_form(&["css"]), "subject", "Hi"), "Der Betreff muss mindestens 4 Zeichen lang sein."),
        (with(thread_form(&["css"]), "author", ""), "Bitte geben Sie Ihren Namen an."),
        (with(thread_form(&["css"]), "content", "kurz"), "Der Beitragstext muss mindestens 10 Zeichen lang sein."),
        (
            with(thread_form(&["css"]), "homepage", "ftp://example.org"),
            "Die Adresse muss mit http:// oder https:// beginnen.",
        ),
        (thread_form(&[]), "Bitte geben Sie mindestens 1 Tags an."),
        (thread_form(&["css", "html", "js", "php"]), "Bitte geben Sie höchstens 3 Tags an."),
        (thread_form(&["css", "unbekannt"]), "Folgende Tags sind unbekannt: unbekannt"),
        (with(thread_form(&["css"]), "author", "rolf b"), "Dieser Name ist bereits vergeben."),
        (with(thread_form(&["css"]), "author", "ro\u{ad}lf\u{a0} b"), "Dieser Name ist bereits vergeben."),
        (with(thread_form(&["css"]), "email", "keine-mail"), "Bitte geben Sie eine gültige E-Mail-Adresse an."),
    ];

    for (form, expected) in cases {
        assert_rejected(post_thread(&app, "/self/new", None, &form).await, expected).await;
    }

    assert!(messages(&pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn denylisted_content_is_rejected(pool: PgPool) {
    let forum = writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    SettingsBuilder::new()
        .forum_id(forum.forum_id)
        .options(
            OptionsBuilder::new()
                .content_black_list(Some(vec!["viagra".to_owned()]))
                .build(),
        )
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let form = with(thread_form(&["css"]), "content", "Billiges VIAGRA gibt es hier!");
    assert_rejected(post_thread(&app, "/self/new", None, &form).await, "Das sieht nach Spam aus.").await;

    assert!(messages(&pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn tag_creators_may_use_unknown_tags(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let badge = BadgeBuilder::new().badge_type(BadgeType::CreateTag).create(&pool).await;
    let creator = UserBuilder::new().create(&pool).await;
    BadgeUserBuilder::new().user(&creator).badge(&badge).create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post_thread(&app, "/self/new", Some(&creator), &thread_form(&["css", "Grid"])).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let response = post_thread(&app, "/self/new", Some(&admin), &thread_form(&["grid", "subgrid"])).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let messages = messages(&pool).await;
    assert_eq!(vec!["css", "grid"], tag_names(&pool, messages[0].message_id).await);
    assert_eq!(vec!["grid", "subgrid"], tag_names(&pool, messages[1].message_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn tag_synonyms_resolve_to_their_tag(pool: PgPool) {
    writable_forum(&pool, "self").await;
    let javascript = TagBuilder::new()
        .tag_name("javascript")
        .slug("javascript")
        .create(&pool)
        .await;
    TagSynonymBuilder::new()
        .tag(&javascript)
        .synonym("js")
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let response = post_thread(&app, "/self/new", None, &thread_form(&["JS"])).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let message = &messages(&pool).await[0];
    assert_eq!(vec!["javascript"], tag_names(&pool, message.message_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn preview_renders_without_saving(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let app = App::new(pool.clone()).await;

    let form = with(thread_form(&["css"]), "content", "Das ist **fett** gedruckt.");
    let form = with(form, "preview", "yes");
    let response = post_thread(&app, "/self/new", None, &form).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("<strong>fett</strong>"), "{body}");
    assert!(messages(&pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn all_forums_need_a_writable_forum_id(pool: PgPool) {
    let writable = writable_forum(&pool, "self").await;
    let readonly = forum(&pool, "readonly", AccessLevel::Read).await;
    let blog = ForumBuilder::new()
        .slug("blog")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .forum_type(ForumType::Blog)
        .create(&pool)
        .await;
    tag(&pool, "css").await;
    let app = App::new(pool.clone()).await;

    for forum_id in [String::new(), readonly.forum_id.to_string(), blog.forum_id.to_string()] {
        let form = with(thread_form(&["css"]), "forum_id", &forum_id);
        assert_rejected(post_thread(&app, "/all/new", None, &form).await, "Bitte wählen Sie ein Forum aus.").await;
    }

    assert!(messages(&pool).await.is_empty());

    let forum_id = writable.forum_id.to_string();
    let form = with(thread_form(&["css"]), "forum_id", &forum_id);
    let response = post_thread(&app, "/all/new", None, &form).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(writable.forum_id, messages(&pool).await[0].forum_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forums_without_write_access_are_forbidden(pool: PgPool) {
    forum(&pool, "readonly", AccessLevel::Read).await;
    tag(&pool, "css").await;
    let app = App::new(pool.clone()).await;

    let response = cf_fixtures::get("/readonly/new").send(&app.router).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());

    let response = post_thread(&app, "/readonly/new", None, &thread_form(&["css"])).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert!(messages(&pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_form_starts_the_form_timer(pool: PgPool) {
    writable_forum(&pool, "self").await;
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/self/new").send(&app.router).await;

    assert_eq!(StatusCode::OK, response.status());

    let cookie = super::set_cookie(&response, NEW_THREAD_FORM).expect("form cookie");
    assert_eq!(Some("/self/new"), cookie.path());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn spam_submissions_are_dropped(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let app = App::new(pool.clone()).await;

    let honeypot = with(thread_form(&["css"]), "website", "https://spam.example.org/");
    let response = post_thread(&app, "/self/new", None, &honeypot).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let response = cf_fixtures::post("/self/new")
        .form(&thread_form(&["css"]))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let response = cf_fixtures::post("/self/new")
        .cookie(super::form_cookie(&app.state.config, NEW_THREAD_FORM, 1))
        .form(&thread_form(&["css"]))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    assert!(messages(&pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn expired_forms_keep_the_input(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let app = App::new(pool.clone()).await;

    let response = cf_fixtures::post("/self/new")
        .cookie(super::form_cookie(&app.state.config, NEW_THREAD_FORM, 5 * 60 * 60))
        .form(&thread_form(&["css"]))
        .send(&app.router)
        .await;

    assert!(super::set_cookie(&response, NEW_THREAD_FORM).is_some());
    assert_rejected(response, CONTENT).await;
    assert!(messages(&pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn mentions_are_stored_in_the_flags(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let user = UserBuilder::new().username("Rolf B").create(&pool).await;
    let app = App::new(pool.clone()).await;

    let form = with(thread_form(&["css"]), "content", "Hallo @Rolf B, wie geht's?\n> @Rolf B schrieb");
    let response = post_thread(&app, "/self/new", None, &form).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        serde_json::json!([["Rolf B", user.user_id, false], ["Rolf B", user.user_id, true]]),
        messages(&pool).await[0].flags["mentions"]
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_form_prefills_the_saved_identity(pool: PgPool) {
    writable_forum(&pool, "self").await;
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/self/new")
        .cookie("cforum_author=J%C3%B6rg%20M%C3%BCller")
        .cookie("cforum_email=joerg@example.org")
        .send(&app.router)
        .await;

    let body = super::body_text(response).await;
    assert!(body.contains(r#"value="Jörg Müller""#), "{body}");
    assert!(body.contains(r#"value="joerg@example.org""#), "{body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn ip_addresses_are_not_stored(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let app = App::new(pool.clone()).await;

    let response = post_thread(&app, "/self/new", None, &thread_form(&["css"])).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let ips: Vec<Option<String>> = sqlx::query_scalar("SELECT ip FROM messages")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(vec![None], ips);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn only_saved_threads_count_against_the_rate_limit(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let app = App::new(pool.clone()).await;

    let preview = with(thread_form(&["css"]), "preview", "yes");
    let invalid = with(thread_form(&["css"]), "subject", "Hi");

    for _ in 0..10 {
        assert_eq!(StatusCode::OK, post_thread(&app, "/self/new", None, &preview).await.status());
        assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, post_thread(&app, "/self/new", None, &invalid).await.status());
    }

    for _ in 0..3 {
        assert_eq!(
            StatusCode::SEE_OTHER,
            post_thread(&app, "/self/new", None, &thread_form(&["css"]))
                .await
                .status()
        );
    }

    let response = post_thread(&app, "/self/new", None, &thread_form(&["css"])).await;
    assert_eq!(StatusCode::TOO_MANY_REQUESTS, response.status());
    assert_eq!(3, messages(&pool).await.len());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn empty_and_duplicate_tag_inputs_are_ignored(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let app = App::new(pool.clone()).await;

    let response = post_thread(&app, "/self/new", None, &thread_form(&["css", "", " CSS "])).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let message = &messages(&pool).await[0];
    assert_eq!(vec!["css"], tag_names(&pool, message.message_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn signed_in_users_are_limited_per_user(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let first = UserBuilder::new().create(&pool).await;
    let second = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    for _ in 0..3 {
        let response = post_thread(&app, "/self/new", Some(&first), &thread_form(&["css"])).await;
        assert_eq!(StatusCode::SEE_OTHER, response.status());
    }

    let response = post_thread(&app, "/self/new", Some(&first), &thread_form(&["css"])).await;
    assert_eq!(StatusCode::TOO_MANY_REQUESTS, response.status());

    let response = post_thread(&app, "/self/new", Some(&second), &thread_form(&["css"])).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let response = post_thread(&app, "/self/new", None, &thread_form(&["css"])).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    assert_eq!(5, messages(&pool).await.len());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admins_and_moderators_are_not_limited(pool: PgPool) {
    writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let badge = BadgeBuilder::new()
        .badge_type(BadgeType::ModeratorTools)
        .create(&pool)
        .await;
    let moderator = UserBuilder::new().create(&pool).await;
    BadgeUserBuilder::new()
        .user(&moderator)
        .badge(&badge)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    for user in [&admin, &moderator] {
        for _ in 0..5 {
            let response = post_thread(&app, "/self/new", Some(user), &thread_form(&["css"])).await;
            assert_eq!(StatusCode::SEE_OTHER, response.status());
        }
    }

    assert_eq!(10, messages(&pool).await.len());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn group_moderators_are_not_limited(pool: PgPool) {
    let forum = writable_forum(&pool, "self").await;
    tag(&pool, "css").await;
    let group_moderator = UserBuilder::new().create(&pool).await;
    let group = GroupBuilder::new().create(&pool).await;
    GroupUserBuilder::new()
        .group(&group)
        .user(&group_moderator)
        .create(&pool)
        .await;
    PermissionBuilder::new()
        .group(&group)
        .forum(&forum)
        .permission(AccessLevel::Moderate)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    for _ in 0..5 {
        let response = post_thread(&app, "/self/new", Some(&group_moderator), &thread_form(&["css"])).await;
        assert_eq!(StatusCode::SEE_OTHER, response.status());
    }

    assert_eq!(5, messages(&pool).await.len());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_tags_must_not_share_a_slug(pool: PgPool) {
    writable_forum(&pool, "self").await;
    TagBuilder::new().tag_name("c++").slug("c").create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post_thread(&app, "/self/new", Some(&admin), &thread_form(&["c#"])).await;

    assert_rejected(response, "„c#“ hätte dieselbe Adresse wie das Tag „c++“").await;
    assert!(messages(&pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_tags_must_not_be_too_long(pool: PgPool) {
    writable_forum(&pool, "self").await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let name = "a".repeat(51);

    let response = post_thread(&app, "/self/new", Some(&admin), &thread_form(&[&name])).await;

    assert_rejected(response, &format!("„{name}“ ist zu lang (höchstens 50 Zeichen)")).await;
    assert!(messages(&pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn form_uses_the_settings_of_the_chosen_forum(pool: PgPool) {
    let forum = writable_forum(&pool, "self").await;
    SettingsBuilder::new()
        .forum_id(forum.forum_id)
        .options(OptionsBuilder::new().max_message_length(Some(20_000)).build())
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let forum_id = forum.forum_id.to_string();
    let form = with(with(thread_form(&[]), "forum_id", &forum_id), "subject", "Hi");
    let body = super::body_text(post_thread(&app, "/all/new", None, &form).await).await;

    assert!(body.contains(r#"maxlength="20000""#), "{body}");

    let body = super::body_text(cf_fixtures::get("/all/new").send(&app.router).await).await;
    let option = format!(r#"<option value="{forum_id}" data-min-length="10" data-max-length="20000""#);

    assert!(body.contains(&option), "{body}");
}
