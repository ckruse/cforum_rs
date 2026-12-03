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
use cf_core::time::today;
use cf_domains::accounts::User;
use cf_domains::groups::PermissionType;
use cf_fixtures::{
    AuditEntryBuilder, BadgeBuilder, BadgeUserBuilder, ForumBuilder, MessageBuilder, OptionsBuilder, SettingsBuilder,
    ThreadBuilder, UserBuilder,
};
use jiff::ToSpan;
use jiff::civil::Date;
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

async fn post(app: &App, user: Option<&User>, path: &str, form: &[(&str, &str)]) -> Response<Body> {
    let request = cf_fixtures::post(path).form(form);

    let request = match user {
        Some(user) => {
            let session = super::logged_in_session(&app.store, user).await;
            request.cookie(super::session_cookie(session))
        }
        None => request,
    };

    request.send(&app.router).await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn portal_is_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let response = get(&app, Some(&user), "/admin").await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn portal_shows_figures_subnav_and_recent_audit_entries(pool: PgPool) {
    let admin = super::admin(&pool).await;
    UserBuilder::new().create(&pool).await;

    AuditEntryBuilder::new()
        .relation("tags")
        .relid(42)
        .act("merge")
        .user(&admin)
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let response = get(&app, Some(&admin), "/admin").await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(r#"<span class="figure">2</span>"#));
    assert!(body.contains(r#"<a href="http://localhost:4001/admin" aria-current="page">Verwaltung</a>"#));
    assert!(body.contains("Tags zusammengeführt"));
    assert!(body.contains("Tag #42"));
    assert!(body.contains("Chefin"));
}

async fn audit_without_user(pool: &PgPool, relation: &str, act: &str, contents: serde_json::Value) {
    audit_entry(pool, relation, 1, act, contents).await;
}

async fn audit_entry(pool: &PgPool, relation: &str, relid: i64, act: &str, contents: serde_json::Value) {
    audit_entry_on(pool, relation, relid, act, contents, today()).await;
}

async fn audit_entry_on(pool: &PgPool, relation: &str, relid: i64, act: &str, contents: serde_json::Value, date: Date) {
    AuditEntryBuilder::new()
        .relation(relation)
        .relid(relid)
        .act(act)
        .contents(contents)
        .created_at(date.at(12, 0, 0, 0))
        .create(pool)
        .await;
}

fn object_cell(content: &str) -> String {
    format!(r#"<span class="cell-label" aria-hidden="true">Objekt: </span>{content}</td>"#)
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn audit_entries_show_and_link_post_titles(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let forum = ForumBuilder::new()
        .slug("self")
        .standard_permission(PermissionType::Write)
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/26/titel")
        .message(MessageBuilder::new().subject("Aktueller Titel"))
        .create(&pool)
        .await;
    let root = thread.message_id;
    let deleted = MessageBuilder::new()
        .thread(&thread)
        .subject("Gelöscht")
        .deleted(true)
        .create(&pool)
        .await;
    let thread_url = "http://localhost:4001/self/2024/nov/26/titel";

    audit_entry(&pool, "messages", root, "update", serde_json::json!({ "subject": "Alter Titel" })).await;
    audit_entry(
        &pool,
        "threads",
        thread.thread_id,
        "move",
        serde_json::json!({ "message_id": root, "messages": [{ "message_id": root, "subject": "Thread-Titel" }] }),
    )
    .await;
    audit_entry(&pool, "messages", deleted.message_id, "destroy", serde_json::json!({ "subject": "Gelöscht" })).await;
    audit_entry(
        &pool,
        "threads",
        999_999,
        "autodestroy",
        serde_json::json!({ "message_id": 999_999, "messages": [{ "message_id": 999_999, "subject": "Verschwunden" }] }),
    )
    .await;
    audit_entry(
        &pool,
        "message_versions",
        5,
        "destroy",
        serde_json::json!({ "message_id": root, "subject": "Version" }),
    )
    .await;
    audit_entry(&pool, "moderation_queue", 77, "update", serde_json::json!({ "message_id": root })).await;

    let app = App::new(pool).await;
    let body = super::body_text(get(&app, Some(&admin), "/admin").await).await;

    let message_link = format!(r##"<a href="{thread_url}/{root}#m{root}">"##);

    assert!(body.contains(&object_cell(&format!("{message_link}Alter Titel</a>"))));
    assert!(body.contains(&object_cell(&format!("{message_link}Thread-Titel</a>"))));
    assert!(body.contains(&object_cell(&format!("{message_link}Version</a>"))));
    assert!(body.contains(&object_cell(r#"<a href="http://localhost:4001/moderation/77">Aktueller Titel</a>"#)));
    assert!(body.contains(&object_cell("Verschwunden")));

    let deleted_id = deleted.message_id;
    let deleted_cell = body
        .split(r#"<span class="cell-label" aria-hidden="true">Objekt: </span>"#)
        .find(|cell| cell.contains(">Gelöscht"))
        .unwrap();

    assert!(deleted_cell.contains(&format!("{thread_url}/{deleted_id}")));
    assert!(deleted_cell.contains("view_all=yes"));
    assert!(deleted_cell.contains(r#"Gelöscht <span class="cf-admin-deleted">(gelöscht)</span></a>"#));
}

fn actor_cell(name: &str) -> String {
    format!(r#"<span class="cell-label" aria-hidden="true">Benutzer: </span>{name}</td>"#)
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn audit_entries_without_user_show_contents_name_or_system(pool: PgPool) {
    let admin = super::admin(&pool).await;

    audit_without_user(&pool, "messages", "create", serde_json::json!({ "author": "Gast" })).await;
    audit_without_user(
        &pool,
        "messages",
        "update",
        serde_json::json!({ "author": "Gast", "edit_author": "Bearbeiter" }),
    )
    .await;
    audit_without_user(&pool, "users", "create", serde_json::json!({ "username": "Neuling" })).await;
    audit_without_user(&pool, "users", "autodestroy", serde_json::json!({ "username": "Alt" })).await;
    audit_without_user(&pool, "tags", "create", serde_json::json!({ "tag_name": "rust" })).await;

    let app = App::new(pool).await;
    let body = super::body_text(get(&app, Some(&admin), "/admin").await).await;

    assert!(body.contains(&actor_cell("Gast")));
    assert!(body.contains(&actor_cell("Bearbeiter")));
    assert!(body.contains(&actor_cell("Neuling")));
    assert!(body.contains(&actor_cell(r#"<span class="cf-admin-system">System</span>"#)));
    assert!(body.contains(&actor_cell(r#"<span class="cf-admin-system">unbekannt</span>"#)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn header_links_administration_only_for_admins(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    let admin_body = super::body_text(get(&app, Some(&admin), "/").await).await;
    let user_body = super::body_text(get(&app, Some(&user), "/").await).await;

    assert!(admin_body.contains(r#"<li class="admin"><a href="http://localhost:4001/admin">Verwaltung</a></li>"#));
    assert!(!user_body.contains(r#"<li class="admin">"#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reset_page_cache_redirects_with_flash(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let app = App::new(pool).await;
    let response = post(&app, Some(&admin), "/admin/page-cache", &[("confirmed", "1")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin#main-content"), super::location(&response));
    assert_eq!(Some(serde_json::json!("Der Seiten-Cache wurde geleert.")), super::flash(&app.store, &response).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reset_page_cache_without_confirmation_shows_confirm_page(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let app = App::new(pool).await;
    let response = post(&app, Some(&admin), "/admin/page-cache", &[]).await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(None, super::flash(&app.store, &response).await);

    let body = super::body_text(response).await;

    assert!(body.contains(r#"<input type="hidden" name="confirmed" value="1">"#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reset_page_cache_is_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let response = post(&app, Some(&user), "/admin/page-cache", &[("confirmed", "1")]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn audit_log_is_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let response = get(&app, Some(&user), "/admin/audit").await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn audit_log_shows_last_seven_days_by_default(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let first_day = today().checked_sub(6.days()).unwrap();
    let too_old = today().checked_sub(7.days()).unwrap();

    audit_entry(&pool, "tags", 1, "create", serde_json::json!({ "tag_name": "heute" })).await;
    audit_entry_on(&pool, "tags", 2, "create", serde_json::json!({ "tag_name": "erster-tag" }), first_day).await;
    audit_entry_on(&pool, "tags", 3, "create", serde_json::json!({ "tag_name": "zu-alt" }), too_old).await;

    let app = App::new(pool).await;
    let response = get(&app, Some(&admin), "/admin/audit").await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("2 Einträge"));
    assert!(body.contains("heute"));
    assert!(body.contains("erster-tag"));
    assert!(!body.contains("zu-alt"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn audit_log_filters_by_date_and_object_and_paginates(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let day = today().checked_sub(3.days()).unwrap();

    for relid in 1..=51 {
        audit_entry_on(&pool, "tags", relid, "create", serde_json::json!({ "tag_name": format!("tag-{relid}") }), day)
            .await;
    }

    audit_entry_on(&pool, "forums", 1, "update", serde_json::json!({ "name": "Forum" }), day).await;

    let app = App::new(pool).await;
    let query = format!("search%5Bfrom%5D={day}&search%5Bto%5D={day}&search%5Bobjects%5D%5B%5D=tags");
    let body = super::body_text(get(&app, Some(&admin), &format!("/admin/audit?{query}")).await).await;

    assert!(body.contains("51 Einträge"));
    assert!(!body.contains("Forum geändert"));
    assert!(body.contains(&format!("{}&#38;p=2", query.replace('&', "&#38;"))));

    let body = super::body_text(get(&app, Some(&admin), &format!("/admin/audit?{query}&p=2")).await).await;

    assert_eq!(1, body.matches("Tag erstellt").count());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn audit_log_rejects_invalid_dates(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let app = App::new(pool).await;
    let response = get(&app, Some(&admin), "/admin/audit?search%5Bfrom%5D=gestern").await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert!(super::body_text(response).await.contains("ist kein gültiges Datum"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn audit_entries_name_and_link_other_objects(pool: PgPool) {
    let admin = super::admin(&pool).await;

    audit_entry(
        &pool,
        "redirections",
        5,
        "create",
        serde_json::json!({ "path": "/alt", "destination": "/neu", "http_status": 301 }),
    )
    .await;
    audit_entry(&pool, "forums", 7, "destroy", serde_json::json!({ "name": "Weg" })).await;

    let app = App::new(pool).await;
    let body = super::body_text(get(&app, Some(&admin), "/admin/audit").await).await;

    assert!(
        body.contains(&object_cell(r#"<a href="http://localhost:4001/admin/redirections/5/edit">/alt ⇒ /neu</a>"#))
    );
    assert!(body.contains(&object_cell("Weg")));
}

async fn load_user(pool: &PgPool, user_id: i64) -> User {
    sqlx::query_as("SELECT * FROM users WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_users_are_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    for path in [
        "/admin/users".to_owned(),
        "/admin/users/new".to_owned(),
        format!("/admin/users/{}/edit", other.user_id),
        format!("/admin/users/{}/delete", other.user_id),
    ] {
        assert_eq!(StatusCode::FORBIDDEN, get(&app, Some(&user), &path).await.status(), "GET {path}");
    }

    let response = post(&app, Some(&user), &format!("/admin/users/{}/delete", other.user_id), &[]).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_users_list_shows_all_but_deleted_users_with_email(pool: PgPool) {
    let admin = super::admin(&pool).await;
    UserBuilder::new()
        .username("Unbestaetigt")
        .email("unconfirmed@example.org")
        .unconfirmed()
        .create(&pool)
        .await;
    UserBuilder::new().username("Inaktiv").active(false).create(&pool).await;
    UserBuilder::new()
        .username("Geloescht")
        .in_deletion(true)
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let response = get(&app, Some(&admin), "/admin/users").await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("Unbestaetigt"));
    assert!(body.contains(r#"<a href="mailto:unconfirmed@example.org">unconfirmed@example.org</a>"#));
    assert!(body.contains("Inaktiv"));
    assert!(!body.contains("Geloescht"));
    assert!(body.contains(r#"<span class="cf-admin-tag">Admin</span>"#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_users_list_searches_by_email_and_hides_own_delete_link(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let found = UserBuilder::new()
        .username("Gefunden")
        .email("treffer@example.org")
        .create(&pool)
        .await;
    UserBuilder::new()
        .username("Anderer")
        .email("other@example.org")
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let response = get(&app, Some(&admin), "/admin/users?s=TREFFER&sort=email&dir=desc").await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("Gefunden"));
    assert!(!body.contains("Anderer"));
    assert!(body.contains(&format!("/admin/users/{}/delete", found.user_id)));

    let response = get(&app, Some(&admin), "/admin/users?s=Chefin").await;
    let body = super::body_text(response).await;

    assert!(body.contains(&format!("/admin/users/{}/edit", admin.user_id)));
    assert!(!body.contains(&format!("/admin/users/{}/delete", admin.user_id)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_creates_confirmed_user(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(
        &app,
        Some(&admin),
        "/admin/users",
        &[
            ("username", "Neuling"),
            ("email", "neuling@example.org"),
            ("admin", "false"),
            ("active", "false"),
            ("active", "true"),
            ("password", "ein sehr langes passwort"),
            ("password_confirmation", "ein sehr langes passwort"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/users"), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Der Benutzer „Neuling“ wurde angelegt.")),
        super::flash(&app.store, &response).await
    );

    let user: User = sqlx::query_as("SELECT * FROM users WHERE username = 'Neuling'")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(Some("neuling@example.org"), user.email.as_deref());
    assert!(user.active);
    assert!(!user.admin);
    assert!(user.confirmed_at.is_some());
    assert!(user.has_password());

    let audited: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM auditing WHERE relation = 'users' AND act = 'create' AND relid = $1 AND user_id = $2",
    )
    .bind(user.user_id)
    .bind(admin.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(1, audited);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_create_rejects_invalid_data(pool: PgPool) {
    let admin = super::admin(&pool).await;
    UserBuilder::new()
        .username("Vergeben")
        .email("taken@example.org")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let response = post(
        &app,
        Some(&admin),
        "/admin/users",
        &[
            ("username", "vergeben"),
            ("email", "TAKEN@example.org"),
            ("password", "kurz"),
            ("password_confirmation", "kurz"),
        ],
    )
    .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("<title>Fehler: Neuer Benutzer"));
    assert!(body.contains("Der Benutzername ist bereits vergeben!"));
    assert!(body.contains("Die E-Mail-Adresse ist bereits vergeben!"));
    assert!(body.contains("Das Passwort muss mindestens 12 Zeichen lang sein!"));
    assert!(body.contains(r##"<a href="#user_username">Benutzername</a>"##));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_update_keeps_password_when_empty(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let user = UserBuilder::new()
        .username("Alt")
        .email("alt@example.org")
        .password("altes passwort 123")
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let response = post(
        &app,
        Some(&admin),
        &format!("/admin/users/{}/edit", user.user_id),
        &[
            ("username", "Neu"),
            ("email", "neu@example.org"),
            ("admin", "false"),
            ("admin", "true"),
            ("active", "false"),
            ("active", "true"),
            ("password", ""),
            ("password_confirmation", ""),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let updated = load_user(&pool, user.user_id).await;

    assert_eq!("Neu", updated.username);
    assert_eq!(Some("neu@example.org"), updated.email.as_deref());
    assert!(updated.admin);
    assert_eq!(user.encrypted_password, updated.encrypted_password);
    assert_eq!(user.session_version, updated.session_version);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_update_with_password_logs_user_out(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let user = UserBuilder::new()
        .email("user@example.org")
        .password("altes passwort 123")
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let response = post(
        &app,
        Some(&admin),
        &format!("/admin/users/{}/edit", user.user_id),
        &[
            ("username", user.username.as_str()),
            ("email", "user@example.org"),
            ("admin", "false"),
            ("active", "false"),
            ("active", "true"),
            ("password", "neues passwort 456"),
            ("password_confirmation", "neues passwort 456"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let updated = load_user(&pool, user.user_id).await;

    assert_ne!(user.encrypted_password, updated.encrypted_password);
    assert_eq!(user.session_version + 1, updated.session_version);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_cannot_change_own_flags(pool: PgPool) {
    let admin = UserBuilder::new()
        .username("Chefin")
        .email("chefin@example.org")
        .admin(true)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let response = get(&app, Some(&admin), &format!("/admin/users/{}/edit", admin.user_id)).await;
    let body = super::body_text(response).await;

    assert!(body.contains("Dies ist Ihr eigenes Benutzerkonto"));
    assert!(!body.contains(r#"name="admin""#));

    let response = post(
        &app,
        Some(&admin),
        &format!("/admin/users/{}/edit", admin.user_id),
        &[
            ("username", "Chefin"),
            ("email", "chefin@example.org"),
            ("admin", "false"),
            ("active", "false"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let updated = load_user(&pool, admin.user_id).await;

    assert!(updated.admin);
    assert!(updated.active);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_deletes_user_after_confirmation(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let user = UserBuilder::new().username("Weg").create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/users/{}/delete", user.user_id);

    let response = get(&app, Some(&admin), &path).await;

    assert_eq!(StatusCode::OK, response.status());
    assert!(super::body_text(response).await.contains("Ja, Benutzerkonto löschen"));

    let response = post(&app, Some(&admin), &path, &[]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/users"), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Das Benutzerkonto „Weg“ wird gelöscht.")),
        super::flash(&app.store, &response).await
    );

    let updated = load_user(&pool, user.user_id).await;

    assert!(updated.in_deletion);

    let jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE job_name = 'DeleteUserJob'")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(1, jobs);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_cannot_delete_own_account(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let app = App::new(pool).await;
    let path = format!("/admin/users/{}/delete", admin.user_id);

    assert_eq!(StatusCode::FORBIDDEN, get(&app, Some(&admin), &path).await.status());
    assert_eq!(StatusCode::FORBIDDEN, post(&app, Some(&admin), &path, &[]).await.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_user_pages_offer_new_user_and_delete_actions(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    let body = super::body_text(get(&app, Some(&admin), "/admin/users").await).await;

    assert!(body.contains(r#"<nav class="cf-button-nav-list cf-admin-actions-nav" aria-label="Aktionen">"#));
    assert!(body.contains(r#"<li><a href="http://localhost:4001/admin/users/new">Neuer Benutzer</a></li>"#));

    let body = super::body_text(get(&app, Some(&admin), &format!("/admin/users/{}/edit", user.user_id)).await).await;

    assert!(body.contains(r#"<li><a href="http://localhost:4001/admin/users/new">Neuer Benutzer</a></li>"#));

    assert!(body.contains(&format!(
        r#"href="http://localhost:4001/admin/users/{}/delete">Benutzer löschen</a>"#,
        user.user_id
    )));

    let body = super::body_text(get(&app, Some(&admin), &format!("/admin/users/{}/edit", admin.user_id)).await).await;

    assert!(!body.contains("Benutzer löschen"));
}

async fn audit_contents(pool: &PgPool, act: &str) -> Vec<(Option<i64>, serde_json::Value)> {
    sqlx::query_as("SELECT user_id, contents FROM auditing WHERE relation = 'badges_users' AND act = $1")
        .bind(act)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn edit_page_lists_badges_and_grant_options(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let granted = BadgeBuilder::new()
        .name("Ehrenmitglied")
        .slug("ehrenmitglied")
        .create(&pool)
        .await;
    BadgeBuilder::new()
        .name("Teamplayer")
        .slug("teamplayer")
        .create(&pool)
        .await;
    BadgeUserBuilder::new()
        .user(&user)
        .badge(&granted)
        .active(false)
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let response = get(&app, Some(&admin), &format!("/admin/users/{}/edit", user.user_id)).await;
    let body = super::body_text(response).await;

    assert!(body.contains(r#"<h2 id="user-badges-title">Medaillen</h2>"#));
    assert!(body.contains(r#"<a href="http://localhost:4001/badges/ehrenmitglied">Ehrenmitglied</a>"#));
    assert!(body.contains(r#"<span class="cf-admin-warning">deaktiviert</span>"#));
    assert!(body.contains(r#"aktivieren<span class="visually-hidden">: Ehrenmitglied</span>"#));
    assert!(body.contains("Teamplayer ("));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_grants_badge_with_notification(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let badge = BadgeBuilder::new()
        .name("Ehrenmitglied")
        .slug("ehrenmitglied")
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let badge_id = badge.badge_id.to_string();
    let response =
        post(&app, Some(&admin), &format!("/admin/users/{}/badges", user.user_id), &[("badge_id", badge_id.as_str())])
            .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(format!("http://localhost:4001/admin/users/{}/edit#user-badges", user.user_id).as_str()),
        super::location(&response)
    );
    assert_eq!(
        Some(serde_json::json!("Die Medaille „Ehrenmitglied“ wurde vergeben.")),
        super::flash(&app.store, &response).await
    );

    let grants: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM badges_users WHERE user_id = $1 AND badge_id = $2")
        .bind(user.user_id)
        .bind(badge.badge_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(1, grants);

    let audits = audit_contents(&pool, "badge-gained").await;

    assert_eq!(1, audits.len());
    assert_eq!(Some(admin.user_id), audits[0].0);
    assert_eq!(Some(user.user_id), audits[0].1["user_id"].as_i64());

    let notifications: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE recipient_id = $1")
        .bind(user.user_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(1, notifications);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_deactivates_and_activates_badge(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let badge = BadgeBuilder::new().name("Ehrenmitglied").create(&pool).await;
    let grant = BadgeUserBuilder::new().user(&user).badge(&badge).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/users/{}/badges/{}/active", user.user_id, grant.badge_user_id);

    let response = post(&app, Some(&admin), &path, &[("active", "false")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(serde_json::json!("Die Medaille „Ehrenmitglied“ wurde deaktiviert.")),
        super::flash(&app.store, &response).await
    );

    let active: bool = sqlx::query_scalar("SELECT active FROM badges_users WHERE badge_user_id = $1")
        .bind(grant.badge_user_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert!(!active);
    assert_eq!(1, audit_contents(&pool, "badge-deactivated").await.len());

    post(&app, Some(&admin), &path, &[("active", "true")]).await;

    let active: bool = sqlx::query_scalar("SELECT active FROM badges_users WHERE badge_user_id = $1")
        .bind(grant.badge_user_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert!(active);
    assert_eq!(1, audit_contents(&pool, "badge-activated").await.len());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_revokes_badge(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let badge = BadgeBuilder::new().name("Ehrenmitglied").create(&pool).await;
    let grant = BadgeUserBuilder::new().user(&user).badge(&badge).create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response =
        post(&app, Some(&admin), &format!("/admin/users/{}/badges/{}/delete", user.user_id, grant.badge_user_id), &[])
            .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(serde_json::json!("Die Medaille „Ehrenmitglied“ wurde entfernt.")),
        super::flash(&app.store, &response).await
    );

    let grants: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM badges_users WHERE badge_user_id = $1")
        .bind(grant.badge_user_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(0, grants);

    let audits = audit_contents(&pool, "badge-removed").await;

    assert_eq!(1, audits.len());
    assert_eq!(Some(user.user_id), audits[0].1["user_id"].as_i64());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn badge_actions_reject_foreign_grants_and_normal_users(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;
    let badge = BadgeBuilder::new().create(&pool).await;
    let foreign = BadgeUserBuilder::new().user(&other).badge(&badge).create(&pool).await;
    let app = App::new(pool).await;

    let active_path = format!("/admin/users/{}/badges/{}/active", user.user_id, foreign.badge_user_id);
    let delete_path = format!("/admin/users/{}/badges/{}/delete", user.user_id, foreign.badge_user_id);
    let grant_path = format!("/admin/users/{}/badges", user.user_id);
    let badge_id = badge.badge_id.to_string();

    assert_eq!(
        StatusCode::NOT_FOUND,
        post(&app, Some(&admin), &active_path, &[("active", "false")])
            .await
            .status()
    );
    assert_eq!(StatusCode::NOT_FOUND, post(&app, Some(&admin), &delete_path, &[]).await.status());
    assert_eq!(
        StatusCode::NOT_FOUND,
        post(&app, Some(&admin), &grant_path, &[("badge_id", "999999")])
            .await
            .status()
    );

    assert_eq!(
        StatusCode::FORBIDDEN,
        post(&app, Some(&user), &active_path, &[("active", "false")])
            .await
            .status()
    );
    assert_eq!(StatusCode::FORBIDDEN, post(&app, Some(&user), &delete_path, &[]).await.status());
    assert_eq!(
        StatusCode::FORBIDDEN,
        post(&app, Some(&user), &grant_path, &[("badge_id", badge_id.as_str())])
            .await
            .status()
    );
}

async fn spam_profile(pool: &PgPool) -> User {
    let user = UserBuilder::new().username("Spam").create(pool).await;
    let options = OptionsBuilder::new()
        .url(Some("https://spam.example/".to_owned()))
        .description(Some("<b>Kauft</b>".to_owned()))
        .twitter_handle(Some("spam".to_owned()))
        .mastodon(Some("https://mastodon.example/@spam".to_owned()))
        .build();

    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(options)
        .create(pool)
        .await;

    user
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_profiles_are_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    assert_eq!(StatusCode::FORBIDDEN, get(&app, Some(&user), "/admin/new-profiles").await.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_profiles_show_personal_data_as_text_with_delete_link(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let spam = spam_profile(&pool).await;
    let app = App::new(pool).await;

    let response = get(&app, Some(&admin), "/admin/new-profiles").await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("https://spam.example/"));
    assert!(body.contains("spam, https://mastodon.example/@spam"));
    assert!(!body.contains(r#"href="https://mastodon.example/@spam""#));
    assert!(!body.contains(r#"href="https://spam.example/""#));
    assert!(body.contains("&#60;b&#62;Kauft") || body.contains("&lt;b&gt;Kauft"));
    assert!(!body.contains("<b>Kauft</b>"));
    assert!(
        body.contains(&format!(
            r#"href="http://localhost:4001/admin/users/{}/delete?from=new-profiles""#,
            spam.user_id
        ))
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_profiles_without_entries_say_so(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let app = App::new(pool).await;

    let body = super::body_text(get(&app, Some(&admin), "/admin/new-profiles").await).await;

    assert!(body.contains("Keine neuen Profile."));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deleting_from_new_profiles_returns_to_new_profiles(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let spam = spam_profile(&pool).await;
    let app = App::new(pool).await;
    let path = format!("/admin/users/{}/delete", spam.user_id);

    let body = super::body_text(get(&app, Some(&admin), &format!("{path}?from=new-profiles")).await).await;

    assert!(body.contains(r#"<input type="hidden" name="from" value="new-profiles">"#));
    assert!(body.contains(r#"<a class="cf-btn" href="http://localhost:4001/admin/new-profiles">Nein, abbrechen</a>"#));

    let body = super::body_text(get(&app, Some(&admin), &path).await).await;

    assert!(!body.contains(r#"name="from""#));

    let response = post(&app, Some(&admin), &path, &[("from", "new-profiles")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/new-profiles"), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn portal_shows_new_profiles_count(pool: PgPool) {
    let admin = super::admin(&pool).await;
    spam_profile(&pool).await;
    let app = App::new(pool).await;

    let body = super::body_text(get(&app, Some(&admin), "/admin").await).await;

    assert!(body.contains(r#"<a href="http://localhost:4001/admin/new-profiles">"#));
    assert!(body.contains("noch nicht öffentlich"));
}
