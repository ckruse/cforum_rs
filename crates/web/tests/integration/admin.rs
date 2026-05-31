use axum::body::Body;
use axum::http::{Response, StatusCode};
use cf_domains::accounts::User;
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

async fn admin(pool: &PgPool) -> User {
    UserBuilder::new().username("Chefin").admin(true).create(pool).await
}

#[sqlx::test(migrations = "../../migrations")]
async fn portal_is_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let response = get(&app, Some(&user), "/admin").await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrations = "../../migrations")]
async fn portal_shows_figures_subnav_and_recent_audit_entries(pool: PgPool) {
    let admin = admin(&pool).await;
    UserBuilder::new().create(&pool).await;

    sqlx::query(
        "INSERT INTO auditing (relation, relid, act, contents, user_id, created_at) VALUES ('tags', 42, 'merge', \
         '{}', $1, NOW() AT TIME ZONE 'utc')",
    )
    .bind(admin.user_id)
    .execute(&pool)
    .await
    .unwrap();

    let app = App::new(pool).await;
    let response = get(&app, Some(&admin), "/admin").await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(r#"<span class="figure">2</span>"#));
    assert!(body.contains(r#"<a href="http://localhost:4001/admin" aria-current="page">Administration</a>"#));
    assert!(body.contains("Tags zusammengeführt"));
    assert!(body.contains("Tag #42"));
    assert!(body.contains("Chefin"));
}

async fn audit_without_user(pool: &PgPool, relation: &str, act: &str, contents: serde_json::Value) {
    audit_entry(pool, relation, 1, act, contents).await;
}

async fn audit_entry(pool: &PgPool, relation: &str, relid: i64, act: &str, contents: serde_json::Value) {
    sqlx::query(
        "INSERT INTO auditing (relation, relid, act, contents, user_id, created_at) VALUES ($1, $2, $3, $4, NULL, \
         NOW() AT TIME ZONE 'utc')",
    )
    .bind(relation)
    .bind(relid)
    .bind(act)
    .bind(sqlx::types::Json(contents))
    .execute(pool)
    .await
    .unwrap();
}

fn object_cell(content: &str) -> String {
    format!(r#"<span class="cell-label" aria-hidden="true">Objekt: </span>{content}</td>"#)
}

#[sqlx::test(migrations = "../../migrations")]
async fn audit_entries_show_and_link_post_titles(pool: PgPool) {
    let admin = admin(&pool).await;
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

#[sqlx::test(migrations = "../../migrations")]
async fn audit_entries_without_user_show_contents_name_or_system(pool: PgPool) {
    let admin = admin(&pool).await;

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

#[sqlx::test(migrations = "../../migrations")]
async fn header_links_administration_only_for_admins(pool: PgPool) {
    let admin = admin(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    let admin_body = super::body_text(get(&app, Some(&admin), "/").await).await;
    let user_body = super::body_text(get(&app, Some(&user), "/").await).await;

    assert!(admin_body.contains(r#"<li class="admin"><a href="http://localhost:4001/admin">Administration</a></li>"#));
    assert!(!user_body.contains(r#"<li class="admin">"#));
}

#[sqlx::test(migrations = "../../migrations")]
async fn reset_page_cache_redirects_with_flash(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool).await;
    let response = post(&app, Some(&admin), "/admin/page-cache", &[("confirmed", "1")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin#main-content"), super::location(&response));
    assert_eq!(Some(serde_json::json!("Der Seiten-Cache wurde geleert.")), super::flash(&app.store, &response).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn reset_page_cache_without_confirmation_shows_confirm_page(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool).await;
    let response = post(&app, Some(&admin), "/admin/page-cache", &[]).await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(None, super::flash(&app.store, &response).await);

    let body = super::body_text(response).await;

    assert!(body.contains(r#"<input type="hidden" name="confirmed" value="1">"#));
}

#[sqlx::test(migrations = "../../migrations")]
async fn reset_page_cache_is_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let response = post(&app, Some(&user), "/admin/page-cache", &[("confirmed", "1")]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}
