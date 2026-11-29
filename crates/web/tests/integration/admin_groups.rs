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
use cf_domains::groups::PermissionType;
use cf_fixtures::{ForumBuilder, GroupBuilder, GroupUserBuilder, PermissionBuilder, UserBuilder};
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
async fn admin_groups_are_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let group = GroupBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let edit = format!("/admin/groups/{}/edit", group.group_id);
    let delete = format!("/admin/groups/{}/delete", group.group_id);

    for path in ["/admin/groups", "/admin/groups/new", edit.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, get(&app, &user, path).await.status(), "GET {path}");
    }

    for path in ["/admin/groups", edit.as_str(), delete.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, post(&app, &user, path, &[]).await.status(), "POST {path}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_creates_group_and_lands_on_edit_page(pool: PgPool) {
    let admin = admin(&pool).await;
    let rey = UserBuilder::new().username("Rey").create(&pool).await;
    let forum = ForumBuilder::new().name("Werkstatt").create(&pool).await;
    let app = App::new(pool.clone()).await;
    let forum_id = forum.forum_id.to_string();
    let rey_id = rey.user_id.to_string();

    let form = [
        ("name", "Moderatoren"),
        ("user_ids", rey_id.as_str()),
        ("permission_forum", forum_id.as_str()),
        ("permission", "moderate"),
    ];
    let response = post(&app, &admin, "/admin/groups", &form).await;

    let group_id: i64 = sqlx::query_scalar("SELECT group_id FROM groups WHERE name = 'Moderatoren'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let edit = format!("http://localhost:4001/admin/groups/{group_id}/edit");

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(edit.as_str()), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Die Gruppe „Moderatoren“ wurde angelegt.")),
        super::flash(&app.store, &response).await
    );

    let body = super::body_text(get(&app, &admin, &edit).await).await;

    assert!(body.contains(&format!(r#"<input type="hidden" name="user_ids" value="{rey_id}">"#)));
    assert!(body.contains(r#"<li data-username="Rey">"#));
    assert!(
        body.contains(
            r#"<img class="avatar" src="http://localhost:4001/assets/images/default_avatar/thumb/missing.png""#
        )
    );
    assert!(body.contains(&format!(r#"<option value="{forum_id}" selected>Werkstatt</option>"#)));
    assert!(body.contains(r#"<option value="moderate" selected>moderieren</option>"#));
    assert!(!body.contains("kein Forum"));
    assert_eq!(2, body.matches(r#"name="permission_forum""#).count());

    let index = super::body_text(get(&app, &admin, "/admin/groups").await).await;

    assert!(index.contains(">Moderatoren</a>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_create_rejects_invalid_group_and_keeps_input(pool: PgPool) {
    let admin = admin(&pool).await;
    let rey = UserBuilder::new().username("Rey").create(&pool).await;
    let app = App::new(pool).await;
    let rey_id = rey.user_id.to_string();

    let response = post(&app, &admin, "/admin/groups", &[("name", ""), ("user_ids", rey_id.as_str())]).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(r##"<a href="#group_name">Name</a>."##));
    assert!(body.contains(&format!(r#"<input type="hidden" name="user_ids" value="{rey_id}">"#)));
    assert!(body.contains("data-group-rows-empty hidden"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn removed_member_loses_access_to_private_forum(pool: PgPool) {
    let admin = admin(&pool).await;
    let rey = UserBuilder::new().create(&pool).await;
    let forum = ForumBuilder::new()
        .slug("intern")
        .standard_permission(PermissionType::Private)
        .create(&pool)
        .await;
    let group = GroupBuilder::new().name("Team").create(&pool).await;
    GroupUserBuilder::new().group(&group).user(&rey).create(&pool).await;
    PermissionBuilder::new()
        .group(&group)
        .forum(&forum)
        .permission(PermissionType::Read)
        .create(&pool)
        .await;
    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &rey).await;
    let before = cf_fixtures::get("/intern")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, before.status());

    let forum_id = forum.forum_id.to_string();
    let path = format!("/admin/groups/{}/edit", group.group_id);
    let form = [
        ("name", "Team"),
        ("permission_forum", forum_id.as_str()),
        ("permission", "read"),
    ];
    let response = post(&app, &admin, &path, &form).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    let after = cf_fixtures::get("/intern")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::NOT_FOUND, after.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_deletes_group_after_confirmation(pool: PgPool) {
    let admin = admin(&pool).await;
    let group = GroupBuilder::new().name("Alt").create(&pool).await;
    GroupUserBuilder::new().group(&group).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/groups/{}/delete", group.group_id);

    let list = super::body_text(get(&app, &admin, "/admin/groups").await).await;

    assert!(list.contains(&format!(r#"action="http://localhost:4001{path}""#)));
    assert!(list.contains(r#"data-confirm="Gruppe wirklich löschen?""#));

    let confirm = post(&app, &admin, &path, &[]).await;

    assert_eq!(StatusCode::OK, confirm.status());

    let confirm = super::body_text(confirm).await;

    assert!(confirm.contains("Ihre 1 Mitglieder verlieren die 0 Forenrechte"));
    assert!(confirm.contains(r#"<input type="hidden" name="confirmed" value="1">"#));

    let response = post(&app, &admin, &path, &[("confirmed", "1")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/groups"), super::location(&response));
    assert_eq!(Some(serde_json::json!("Die Gruppe „Alt“ wurde gelöscht.")), super::flash(&app.store, &response).await);

    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM groups_users WHERE group_id = $1")
        .bind(group.group_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(0, remaining);
}
