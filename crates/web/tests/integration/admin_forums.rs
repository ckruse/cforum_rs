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
use cf_domains::forums::{self, Forum};
use cf_domains::groups::PermissionType;
use cf_fixtures::{ForumBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

async fn get(app: &App, user: Option<&User>, path: &str) -> Response<Body> {
    let request = cf_fixtures::get(path);

    let request = match user {
        Some(user) => {
            let session = super::logged_in_session(&app.store, user).await;
            request.cookie(super::session_cookie(session))
        }
        None => request,
    };

    request.send(&app.router).await
}

async fn post(app: &App, user: &User, path: &str, form: &[(&str, &str)]) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::post(path)
        .form(form)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn admin(pool: &PgPool) -> User {
    UserBuilder::new().username("Chefin").admin(true).create(pool).await
}

async fn load_forum(pool: &PgPool, forum_id: i64) -> Forum {
    sqlx::query_as("SELECT * FROM forums WHERE forum_id = $1")
        .bind(forum_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn audit_acts(pool: &PgPool, forum_id: i64) -> Vec<(String, Option<i64>)> {
    sqlx::query_as("SELECT act, user_id FROM auditing WHERE relation = 'forums' AND relid = $1 ORDER BY auditing_id")
        .bind(forum_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

fn forum_form<'a>(slug: &'a str, permission: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("name", "Selfhtml-Forum"),
        ("short_name", "Forum"),
        ("slug", slug),
        ("description", "Fragen und Antworten"),
        ("keywords", "html, css"),
        ("standard_permission", permission),
        ("forum_type", "forum"),
        ("position", "3"),
        ("active", "false"),
        ("active", "true"),
        ("visible", "false"),
    ]
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_forums_are_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let forum = ForumBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let edit = format!("/admin/forums/{}/edit", forum.forum_id);
    let delete = format!("/admin/forums/{}/delete", forum.forum_id);

    for path in ["/admin/forums", "/admin/forums/new", edit.as_str(), delete.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, get(&app, Some(&user), path).await.status(), "GET {path}");
    }

    for path in ["/admin/forums", edit.as_str(), delete.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, post(&app, &user, path, &[]).await.status(), "POST {path}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_forums_list_orders_by_position_with_counts(pool: PgPool) {
    let admin = admin(&pool).await;
    let second = ForumBuilder::new().name("Zweites").position(2).create(&pool).await;
    ForumBuilder::new()
        .name("Erstes")
        .position(1)
        .visible(false)
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new().forum(&second).create(&pool).await;
    MessageBuilder::new().thread(&thread).create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = get(&app, Some(&admin), "/admin/forums").await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    let first = body.find(">Erstes</a>").unwrap();
    let later = body.find(">Zweites</a>").unwrap();

    assert!(first < later);
    assert!(body.contains("ausgeblendet"));
    assert!(body.contains(r#"<li><a href="http://localhost:4001/admin/forums/new">Neues Forum</a></li>"#));

    let (threads, messages) = forums::forum_counts(second.forum_id, &pool).await.unwrap();

    assert!(body.contains(&format!(r#"<span class="cell-label" aria-hidden="true">Threads: </span>{threads}</td>"#)));
    assert!(body.contains(&format!(r#"<span class="cell-label" aria-hidden="true">Beiträge: </span>{messages}</td>"#)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_forum_form_suggests_next_position(pool: PgPool) {
    let admin = admin(&pool).await;
    ForumBuilder::new().position(4).create(&pool).await;
    let app = App::new(pool).await;

    let body = super::body_text(get(&app, Some(&admin), "/admin/forums/new").await).await;

    assert!(body.contains(r#"name="position" type="number" value="5""#));
    assert!(body.contains(r#"<option value="private" selected>privat</option>"#));
    assert!(!body.contains(r#"value="moderate""#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_creates_forum(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &admin, "/admin/forums", &forum_form("selfhtml", "read")).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/forums"), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Das Forum „Selfhtml-Forum“ wurde angelegt.")),
        super::flash(&app.store, &response).await
    );

    let forum = app
        .state
        .forums()
        .iter()
        .find(|forum| forum.slug == "selfhtml")
        .cloned()
        .unwrap();

    assert_eq!("Selfhtml-Forum", forum.name);
    assert_eq!("Forum", forum.short_name);
    assert_eq!(Some("Fragen und Antworten".to_owned()), forum.description);
    assert_eq!(Some("html, css".to_owned()), forum.keywords);
    assert_eq!(PermissionType::Read, forum.standard_permission);
    assert_eq!(3, forum.position);
    assert!(forum.active);
    assert!(!forum.visible);
    assert_eq!(vec![("create".to_owned(), Some(admin.user_id))], audit_acts(&pool, forum.forum_id).await);

    assert_eq!(StatusCode::OK, get(&app, None, "/selfhtml").await.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_create_rejects_invalid_forums(pool: PgPool) {
    let admin = admin(&pool).await;
    ForumBuilder::new().slug("vergeben").create(&pool).await;
    let app = App::new(pool.clone()).await;

    for (slug, permission, message) in [
        ("admin", "read", "Dieser Slug ist reserviert!"),
        ("m123", "read", "Dieser Slug ist reserviert!"),
        ("vergeben", "read", "Der Slug ist bereits vergeben!"),
        ("Mit Leer", "read", "Der Slug darf nur aus Kleinbuchstaben"),
        ("x", "read", "Der Slug muss mindestens 2 Zeichen lang sein!"),
        ("passt", "moderate", "Bitte wählen Sie ein gültiges Standard-Recht aus!"),
    ] {
        let response = post(&app, &admin, "/admin/forums", &forum_form(slug, permission)).await;

        assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status(), "{slug}/{permission}");

        let body = super::body_text(response).await;

        assert!(body.contains(message), "{slug}/{permission}");
        assert!(body.contains("Es ist etwas schief gelaufen!"));
    }

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM forums")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(1, count);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_updates_forum(pool: PgPool) {
    let admin = admin(&pool).await;
    let forum = ForumBuilder::new().slug("alt").create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/forums/{}/edit", forum.forum_id);

    let body = super::body_text(get(&app, Some(&admin), &path).await).await;

    assert!(body.contains(r#"value="alt""#));
    assert!(body.contains("Forum löschen"));

    let response = post(&app, &admin, &path, &forum_form("neu", "known-write")).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(serde_json::json!("Das Forum „Selfhtml-Forum“ wurde gespeichert.")),
        super::flash(&app.store, &response).await
    );

    let updated = load_forum(&pool, forum.forum_id).await;

    assert_eq!("neu", updated.slug);
    assert_eq!(PermissionType::KnownWrite, updated.standard_permission);
    assert_eq!(vec![("update".to_owned(), Some(admin.user_id))], audit_acts(&pool, forum.forum_id).await);
    assert!(app.state.forums().iter().any(|forum| forum.slug == "neu"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn slug_is_locked_while_forum_has_threads(pool: PgPool) {
    let admin = admin(&pool).await;
    let forum = ForumBuilder::new().slug("alt").create(&pool).await;
    ThreadBuilder::new().forum(&forum).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/forums/{}/edit", forum.forum_id);

    let body = super::body_text(get(&app, Some(&admin), &path).await).await;

    assert!(body.contains("solange das Forum Threads enthält."));
    assert!(body.contains(" readonly "));

    let response = post(&app, &admin, &path, &forum_form("neu", "read")).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert_eq!("alt", load_forum(&pool, forum.forum_id).await.slug);

    let response = post(&app, &admin, &path, &forum_form("alt", "read")).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_deletes_forum_after_slug_confirmation(pool: PgPool) {
    let admin = admin(&pool).await;
    let forum = ForumBuilder::new()
        .slug("weg")
        .name("Weg")
        .standard_permission(PermissionType::Read)
        .create(&pool)
        .await;
    ThreadBuilder::new().forum(&forum).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/forums/{}/delete", forum.forum_id);

    let body = super::body_text(get(&app, Some(&admin), &path).await).await;

    assert!(body.contains("Ja, Forum löschen"));
    assert!(body.contains("Zur Bestätigung den Slug „weg“ eingeben"));

    let response = post(&app, &admin, &path, &[("confirmation", "falsch")]).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert!(
        super::body_text(response)
            .await
            .contains("Der eingegebene Slug stimmt nicht überein!")
    );
    assert!(!load_forum(&pool, forum.forum_id).await.in_deletion);

    let response = post(&app, &admin, &path, &[("confirmation", "weg")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(serde_json::json!("Das Forum „Weg“ wird gelöscht.")), super::flash(&app.store, &response).await);

    let marked = load_forum(&pool, forum.forum_id).await;

    assert!(marked.in_deletion);
    assert!(!marked.active);
    assert!(!marked.visible);
    assert_eq!(vec![("destroy".to_owned(), Some(admin.user_id))], audit_acts(&pool, forum.forum_id).await);

    let jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE job_name = 'DeleteForumJob'")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(1, jobs);
    assert_eq!(StatusCode::NOT_FOUND, get(&app, None, "/weg").await.status());

    let body = super::body_text(get(&app, Some(&admin), "/admin/forums").await).await;

    assert!(body.contains("wird gelöscht"));

    let edit = format!("/admin/forums/{}/edit", forum.forum_id);

    for response in [
        get(&app, Some(&admin), &edit).await,
        post(&app, &admin, &edit, &forum_form("weg", "read")).await,
        get(&app, Some(&admin), &path).await,
        post(&app, &admin, &path, &[("confirmation", "weg")]).await,
    ] {
        assert_eq!(StatusCode::SEE_OTHER, response.status());
        assert_eq!(Some("http://localhost:4001/admin/forums"), super::location(&response));
    }
}

const ROUTER_SOURCES: [&str; 5] = [
    include_str!("../../src/lib.rs"),
    include_str!("../../../web_admin/src/lib.rs"),
    include_str!("../../../web_community/src/lib.rs"),
    include_str!("../../../web_forum/src/lib.rs"),
    include_str!("../../../web_users/src/lib.rs"),
];

fn router_body(source: &str) -> Vec<&str> {
    source
        .lines()
        .skip_while(|line| !line.starts_with("pub fn route"))
        .take_while(|line| *line != "}")
        .collect()
}

fn top_level_segments(source: &str) -> Vec<String> {
    let lines = router_body(source);
    let mut segments = Vec::new();

    for (idx, line) in lines.iter().enumerate() {
        let Some(call) = line
            .strip_prefix("        .")
            .or_else(|| line.strip_prefix("    Router::new()."))
        else {
            continue;
        };

        let candidate = if call.ends_with('(') {
            lines.get(idx + 1).map(|next| next.trim()).unwrap_or_default()
        } else {
            call.split_once('(').map(|(_, rest)| rest).unwrap_or_default()
        };

        let Some(path) = candidate.strip_prefix("\"/") else {
            continue;
        };

        let segment = path.split(['/', '"']).next().unwrap_or_default();

        if !segment.is_empty() {
            segments.push(segment.to_owned());
        }
    }

    segments
}

#[test]
fn every_top_level_route_is_a_reserved_forum_slug() {
    let segments = ROUTER_SOURCES
        .into_iter()
        .flat_map(top_level_segments)
        .collect::<Vec<_>>();

    assert!(segments.contains(&"admin".to_owned()));
    assert!(segments.contains(&"all".to_owned()));

    let missing = segments
        .into_iter()
        .filter(|segment| cf_domains::slug::slugify(segment).as_deref() == Some(segment.as_str()))
        .filter(|segment| !forums::reserved_slug(segment))
        .collect::<Vec<_>>();

    assert_eq!(Vec::<String>::new(), missing);
}

fn blog_form<'a>(slug: &'a str, forum_type: &'a str, host: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("name", "Weblog"),
        ("short_name", "Weblog"),
        ("slug", slug),
        ("description", "Artikel"),
        ("standard_permission", "read"),
        ("forum_type", forum_type),
        ("host", host),
        ("position", "3"),
        ("active", "true"),
        ("visible", "true"),
    ]
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_creates_blog_with_normalized_host(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &admin, "/admin/forums", &blog_form("weblog", "blog", " Blog.Example.org:8080 ")).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let host: Option<String> = sqlx::query_scalar("SELECT host FROM forums WHERE slug = 'weblog'")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(Some("blog.example.org:8080".to_owned()), host);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_rejects_invalid_hosts(pool: PgPool) {
    let admin = admin(&pool).await;
    ForumBuilder::new()
        .slug("vergeben")
        .forum_type(forums::ForumType::Blog)
        .host("taken.example.org")
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    for (forum_type, host, message) in [
        ("blog", "", "Bitte geben Sie für ein Weblog einen Host an!"),
        ("forum", "blog.example.org", "Ein Host kann nur für Weblogs angegeben werden!"),
        ("blog", "https://blog.example.org", "Bitte geben Sie einen gültigen Host"),
        ("blog", "Taken.Example.org", "Der Host ist bereits vergeben!"),
        ("blog", "LOCALHOST:4001", "Der Host darf nicht der Host des Forums sein!"),
    ] {
        let response = post(&app, &admin, "/admin/forums", &blog_form("neu", forum_type, host)).await;

        assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status(), "{forum_type}/{host}");

        let body = super::body_text(response).await;

        assert!(body.contains(message), "{forum_type}/{host}");
    }
}
