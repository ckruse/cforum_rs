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
use cf_domains::search::sections::SectionType;
use cf_fixtures::{ForumBuilder, SearchDocumentBuilder, SearchSectionBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

async fn get(app: &App, user: &User, path: &str) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::get(path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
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

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_search_sections_are_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let section_id = SearchSectionBuilder::new().create(&pool).await.search_section_id;
    let app = App::new(pool).await;
    let edit = format!("/admin/search-sections/{section_id}/edit");
    let delete = format!("/admin/search-sections/{section_id}/delete");

    for path in [
        "/admin/search-sections",
        "/admin/search-sections/new",
        edit.as_str(),
        delete.as_str(),
    ] {
        assert_eq!(StatusCode::FORBIDDEN, get(&app, &user, path).await.status(), "GET {path}");
    }

    for path in ["/admin/search-sections", edit.as_str(), delete.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, post(&app, &user, path, &[]).await.status(), "POST {path}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_lists_search_sections(pool: PgPool) {
    let admin = admin(&pool).await;
    let forum = ForumBuilder::new().name("SELFHTML").create(&pool).await;
    let section = SearchSectionBuilder::new()
        .forum(&forum)
        .name("Forum SELFHTML")
        .active_by_default(true)
        .create(&pool)
        .await;
    SearchDocumentBuilder::new().section(&section).create(&pool).await;
    let app = App::new(pool).await;

    let body = super::body_text(get(&app, &admin, "/admin/search-sections").await).await;

    assert!(body.contains(&format!(
        r#"<a href="http://localhost:4001/admin/search-sections/{}/edit">Forum SELFHTML</a>"#,
        section.search_section_id
    )));
    assert!(body.contains(r#"<span class="cell-label" aria-hidden="true">Forum: </span>SELFHTML"#));
    assert!(body.contains(r#"<span class="cell-label" aria-hidden="true">Standardmäßig aktiv: </span>ja"#));
    assert!(body.contains(r#"<span class="cell-label" aria-hidden="true">Dokumente: </span>1"#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_creates_search_section_and_reloads_cache(pool: PgPool) {
    let admin = admin(&pool).await;
    let forum = ForumBuilder::new().name("SELFHTML").create(&pool).await;
    let app = App::new(pool.clone()).await;
    let forum_id = forum.forum_id.to_string();

    let form = super::body_text(get(&app, &admin, "/admin/search-sections/new").await).await;

    assert!(form.contains(r#"<input id="section_position" name="position" type="number" value="1""#));

    let response = post(
        &app,
        &admin,
        "/admin/search-sections",
        &[
            ("name", "SELFHTML-Forum"),
            ("position", "4"),
            ("section_type", "forum"),
            ("forum_id", &forum_id),
            ("active_by_default", "false"),
            ("active_by_default", "true"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/search-sections"), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Der Suchbereich „SELFHTML-Forum“ wurde angelegt.")),
        super::flash(&app.store, &response).await
    );

    let sections = app.state.search_sections();
    let section = sections
        .iter()
        .find(|section| section.name == "SELFHTML-Forum")
        .expect("section should be cached");

    assert_eq!(Some(forum.forum_id), section.forum_id);
    assert_eq!(SectionType::Forum, section.section_type);
    assert_eq!(4, section.position);
    assert!(section.active_by_default);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_create_rejects_missing_forum(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool).await;

    let response = post(
        &app,
        &admin,
        "/admin/search-sections",
        &[
            ("name", "Ohne Forum"),
            ("position", "1"),
            ("section_type", "forum"),
            ("forum_id", ""),
        ],
    )
    .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("<title>Fehler: Neuer Suchbereich"));
    assert!(body.contains(r##"<a href="#section_forum_id">Forum</a>"##));
    assert!(body.contains("Bitte wählen Sie ein Forum aus!"));
    assert!(body.contains(r#"aria-describedby="forum_id-errors forum_id-help" aria-invalid="true""#));
    assert!(body.contains(r#"value="Ohne Forum""#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_form_marks_taken_forums_and_cites(pool: PgPool) {
    let admin = admin(&pool).await;
    let taken = ForumBuilder::new().name("Vergeben").create(&pool).await;
    let free = ForumBuilder::new().name("Frei").create(&pool).await;
    SearchSectionBuilder::new().forum(&taken).create(&pool).await;
    SearchSectionBuilder::new().cites().name("Zitate").create(&pool).await;
    let app = App::new(pool).await;

    let body = super::body_text(get(&app, &admin, "/admin/search-sections/new").await).await;

    assert!(body.contains(&format!(
        r#"<option value="{}" disabled>Vergeben (hat bereits einen Suchbereich)</option>"#,
        taken.forum_id
    )));
    assert!(body.contains(&format!(r#"<option value="{}">Frei</option>"#, free.forum_id)));
    assert!(body.contains(r#"<option value="cites" disabled>Zitate (bereits vorhanden)</option>"#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_updates_search_section(pool: PgPool) {
    let admin = admin(&pool).await;
    let section = SearchSectionBuilder::new().cites().name("Zitate").create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/search-sections/{}/edit", section.search_section_id);

    let form = super::body_text(get(&app, &admin, &path).await).await;

    assert!(form.contains(r#"<option value="cites" selected>Zitate</option>"#));

    let response = post(
        &app,
        &admin,
        &path,
        &[
            ("name", "Zitatesammlung"),
            ("position", "9"),
            ("section_type", "cites"),
            ("forum_id", ""),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(serde_json::json!("Der Suchbereich „Zitatesammlung“ wurde gespeichert.")),
        super::flash(&app.store, &response).await
    );

    let sections = app.state.search_sections();
    let cached = sections
        .iter()
        .find(|cached| cached.search_section_id == section.search_section_id)
        .expect("section should be cached");

    assert_eq!("Zitatesammlung", cached.name);
    assert_eq!(9, cached.position);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_edit_locks_type_and_forum_with_documents(pool: PgPool) {
    let admin = admin(&pool).await;
    let forum = ForumBuilder::new().name("SELFHTML").create(&pool).await;
    let section = SearchSectionBuilder::new().forum(&forum).create(&pool).await;
    SearchDocumentBuilder::new().section(&section).create(&pool).await;
    let app = App::new(pool).await;
    let path = format!("/admin/search-sections/{}/edit", section.search_section_id);

    let body = super::body_text(get(&app, &admin, &path).await).await;

    assert!(body.contains("Art und Forum können nicht geändert werden"));
    assert!(body.contains("<dd>SELFHTML</dd>"));
    assert!(!body.contains(r#"name="section_type""#));
    assert!(!body.contains(r#"name="forum_id""#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_starts_search_section_deletion_after_confirmation(pool: PgPool) {
    let admin = admin(&pool).await;
    let section = SearchSectionBuilder::new().name("Alt").create(&pool).await;
    SearchDocumentBuilder::new().section(&section).create(&pool).await;
    SearchDocumentBuilder::new().section(&section).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/search-sections/{}/delete", section.search_section_id);

    let confirm = super::body_text(get(&app, &admin, &path).await).await;

    assert!(confirm.contains("2 Dokumente verschwinden aus dem Suchindex"));
    assert!(confirm.contains("die Dokumente werden im Hintergrund gelöscht"));
    assert!(confirm.contains("wird automatisch wieder ein Suchbereich für das Forum angelegt"));

    let response = post(&app, &admin, &path, &[]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/search-sections"), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Der Suchbereich „Alt“ wird gelöscht.")),
        super::flash(&app.store, &response).await
    );
    assert!(
        !app.state
            .search_sections()
            .iter()
            .any(|cached| cached.search_section_id == section.search_section_id)
    );

    let (documents, jobs): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM search_documents), (SELECT COUNT(*) FROM jobs WHERE job_name = \
         'DeleteSearchSectionJob')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!((2, 1), (documents, jobs));

    let index = super::body_text(get(&app, &admin, "/admin/search-sections").await).await;

    assert!(index.contains(r#"Alt <span class="cf-admin-warning">wird gelöscht</span>"#));
    assert!(!index.contains(&format!("/admin/search-sections/{}/edit", section.search_section_id)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_cannot_touch_search_section_in_deletion(pool: PgPool) {
    let admin = admin(&pool).await;
    let section_id = SearchSectionBuilder::new()
        .in_deletion(true)
        .create(&pool)
        .await
        .search_section_id;
    let app = App::new(pool).await;
    let edit = format!("/admin/search-sections/{section_id}/edit");
    let delete = format!("/admin/search-sections/{section_id}/delete");
    let in_deletion = Some(serde_json::json!("Dieser Suchbereich wird gerade gelöscht."));

    for path in [edit.as_str(), delete.as_str()] {
        let response = get(&app, &admin, path).await;

        assert_eq!(StatusCode::SEE_OTHER, response.status(), "GET {path}");
        assert_eq!(in_deletion, super::flash(&app.store, &response).await, "GET {path}");

        let response = post(&app, &admin, path, &[("name", "Neu"), ("position", "1")]).await;

        assert_eq!(StatusCode::SEE_OTHER, response.status(), "POST {path}");
        assert_eq!(in_deletion, super::flash(&app.store, &response).await, "POST {path}");
    }
}
