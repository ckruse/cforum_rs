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
use cf_fixtures::{BadgeBuilder, BadgeGroupBuilder, UserBuilder};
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

async fn group_badge_ids(pool: &PgPool, badge_group_id: i64) -> Vec<i64> {
    sqlx::query_scalar("SELECT badge_id FROM badges_badge_groups WHERE badge_group_id = $1 ORDER BY badge_id")
        .bind(badge_group_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_badge_groups_are_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let badge_group_id = BadgeGroupBuilder::new().create(&pool).await.badge_group_id;
    let app = App::new(pool).await;
    let edit = format!("/admin/badge-groups/{badge_group_id}/edit");
    let delete = format!("/admin/badge-groups/{badge_group_id}/delete");

    for path in ["/admin/badge-groups", "/admin/badge-groups/new", edit.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, get(&app, &user, path).await.status(), "GET {path}");
    }

    for path in ["/admin/badge-groups", edit.as_str(), delete.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, post(&app, &user, path, &[]).await.status(), "POST {path}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_creates_badge_group_and_lands_on_edit_page(pool: PgPool) {
    let admin = admin(&pool).await;
    let chosen = BadgeBuilder::new().name("Ehrennadel").create(&pool).await;
    let other = BadgeBuilder::new().name("Anstecker").create(&pool).await;
    let app = App::new(pool.clone()).await;
    let chosen_id = chosen.badge_id.to_string();

    let response =
        post(&app, &admin, "/admin/badge-groups", &[("name", "Auszeichnungen"), ("badge_ids", &chosen_id)]).await;

    let badge_group_id: i64 =
        sqlx::query_scalar("SELECT badge_group_id FROM badge_groups WHERE name = 'Auszeichnungen'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let edit = format!("http://localhost:4001/admin/badge-groups/{badge_group_id}/edit");

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(edit.as_str()), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Die Medaillen-Gruppe „Auszeichnungen“ wurde angelegt.")),
        super::flash(&app.store, &response).await
    );
    assert_eq!(vec![chosen.badge_id], group_badge_ids(&pool, badge_group_id).await);

    let body = super::body_text(get(&app, &admin, &edit).await).await;

    assert!(body.contains(r#"value="Auszeichnungen""#));
    assert!(body.contains(&format!(
        r#"<input id="badge_group_badge_{0}" type="checkbox" name="badge_ids" value="{0}" checked>"#,
        chosen.badge_id
    )));
    assert!(body.contains(&format!(
        r#"<input id="badge_group_badge_{0}" type="checkbox" name="badge_ids" value="{0}">"#,
        other.badge_id
    )));
    assert!(body.contains("Medaillen-Gruppe löschen"));

    let index = super::body_text(get(&app, &admin, "/admin/badge-groups").await).await;

    assert!(index.contains(">Auszeichnungen</a>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_create_rejects_duplicate_name_and_keeps_selection(pool: PgPool) {
    let admin = admin(&pool).await;
    let badge = BadgeBuilder::new().create(&pool).await;
    BadgeGroupBuilder::new().name("Vergeben").create(&pool).await;
    let app = App::new(pool).await;
    let badge_id = badge.badge_id.to_string();

    let response = post(&app, &admin, "/admin/badge-groups", &[("name", "vergeben"), ("badge_ids", &badge_id)]).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(r##"<a href="#badge_group_name">Name</a>"##));
    assert!(body.contains("Es gibt bereits eine Medaillen-Gruppe mit diesem Namen!"));
    assert!(body.contains(r#"aria-invalid="true""#));
    assert!(body.contains(&format!(r#"value="{badge_id}" checked>"#)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_updates_badge_group(pool: PgPool) {
    let admin = admin(&pool).await;
    let old = BadgeBuilder::new().create(&pool).await;
    let new = BadgeBuilder::new().create(&pool).await;
    let badge_group_id = BadgeGroupBuilder::new()
        .name("Alt")
        .badge(&old)
        .create(&pool)
        .await
        .badge_group_id;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/badge-groups/{badge_group_id}/edit");
    let new_id = new.badge_id.to_string();

    let response = post(&app, &admin, &path, &[("name", "Neu"), ("badge_ids", &new_id)]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(serde_json::json!("Die Medaillen-Gruppe „Neu“ wurde gespeichert.")),
        super::flash(&app.store, &response).await
    );
    assert_eq!(vec![new.badge_id], group_badge_ids(&pool, badge_group_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_deletes_badge_group_after_confirmation(pool: PgPool) {
    let admin = admin(&pool).await;
    let first = BadgeBuilder::new().create(&pool).await;
    let second = BadgeBuilder::new().create(&pool).await;
    let badge_group_id = BadgeGroupBuilder::new()
        .name("Alt")
        .badge(&first)
        .badge(&second)
        .create(&pool)
        .await
        .badge_group_id;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/badge-groups/{badge_group_id}/delete");

    let list = super::body_text(get(&app, &admin, "/admin/badge-groups").await).await;

    assert!(list.contains(&format!(r#"action="http://localhost:4001{path}""#)));
    assert!(list.contains(r#"data-confirm="Medaillen-Gruppe wirklich löschen?""#));

    let confirm = post(&app, &admin, &path, &[]).await;

    assert_eq!(StatusCode::OK, confirm.status());

    let confirm = super::body_text(confirm).await;

    assert!(confirm.contains("Die Gruppe enthält 2 Medaillen"));
    assert!(confirm.contains(r#"<input type="hidden" name="confirmed" value="1">"#));

    let response = post(&app, &admin, &path, &[("confirmed", "1")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/badge-groups"), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Die Medaillen-Gruppe „Alt“ wurde gelöscht.")),
        super::flash(&app.store, &response).await
    );

    let remaining: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM badge_groups WHERE badge_group_id = $1), (SELECT COUNT(*) FROM badges WHERE \
         badge_id = ANY($2))",
    )
    .bind(badge_group_id)
    .bind([first.badge_id, second.badge_id])
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!((0, 2), remaining);
}
