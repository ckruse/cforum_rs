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
use cf_fixtures::{BadgeBuilder, BadgeUserBuilder, UserBuilder};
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

fn badge_form<'a>(name: &'a str, slug: &'a str, badge_type: &'a str) -> [(&'a str, &'a str); 7] {
    [
        ("name", name),
        ("slug", slug),
        ("order", "3"),
        ("score_needed", ""),
        ("badge_medal_type", "silver"),
        ("badge_type", badge_type),
        ("description", "Für besondere Verdienste."),
    ]
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_badges_are_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let badge = BadgeBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let edit = format!("/admin/badges/{}/edit", badge.badge_id);
    let delete = format!("/admin/badges/{}/delete", badge.badge_id);

    for path in ["/admin/badges", "/admin/badges/new", edit.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, get(&app, &user, path).await.status(), "GET {path}");
    }

    for path in ["/admin/badges", edit.as_str(), delete.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, post(&app, &user, path, &[]).await.status(), "POST {path}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_creates_badge_and_lands_on_edit_page(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &admin, "/admin/badges", &badge_form("Ehrennadel", "ehrennadel", "custom")).await;

    let badge_id: i64 = sqlx::query_scalar("SELECT badge_id FROM badges WHERE slug = 'ehrennadel'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let edit = format!("http://localhost:4001/admin/badges/{badge_id}/edit");

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(edit.as_str()), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Die Medaille „Ehrennadel“ wurde angelegt.")),
        super::flash(&app.store, &response).await
    );

    let body = super::body_text(get(&app, &admin, &edit).await).await;

    assert!(body.contains(r#"value="Ehrennadel""#));
    assert!(body.contains(r#"<option value="silver" selected>Silber-Medaille</option>"#));
    assert!(body.contains(r#"<option value="custom" selected>benutzerdefiniert</option>"#));
    assert!(body.contains("Medaille löschen"));

    let index = super::body_text(get(&app, &admin, "/admin/badges").await).await;

    assert!(index.contains(">Ehrennadel</a>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_create_rejects_invalid_badge_and_keeps_input(pool: PgPool) {
    let admin = admin(&pool).await;
    BadgeBuilder::new().slug("vergeben").create(&pool).await;
    let app = App::new(pool).await;

    let response = post(&app, &admin, "/admin/badges", &badge_form("", "vergeben", "custom")).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(r##"<a href="#badge_name">Name</a>, <a href="#badge_slug">Slug</a>"##));
    assert!(body.contains("Es gibt bereits eine Medaille mit diesem Slug!"));
    assert!(body.contains(r#"aria-invalid="true""#));
    assert!(body.contains("Für besondere Verdienste."));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_updates_badge(pool: PgPool) {
    let admin = admin(&pool).await;
    let badge = BadgeBuilder::new().name("Alt").slug("alt").create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/badges/{}/edit", badge.badge_id);

    let response = post(&app, &admin, &path, &badge_form("Neu", "neu", "custom")).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(serde_json::json!("Die Medaille „Neu“ wurde gespeichert.")),
        super::flash(&app.store, &response).await
    );

    let slug: String = sqlx::query_scalar("SELECT slug FROM badges WHERE badge_id = $1")
        .bind(badge.badge_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!("neu", slug);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn system_badge_form_locks_slug_and_type_and_cannot_be_deleted(pool: PgPool) {
    let admin = admin(&pool).await;
    let badge = BadgeBuilder::new()
        .slug("retag")
        .badge_type(BadgeType::Retag)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;
    let edit = format!("/admin/badges/{}/edit", badge.badge_id);
    let delete = format!("/admin/badges/{}/delete", badge.badge_id);

    let body = super::body_text(get(&app, &admin, &edit).await).await;

    assert!(body.contains("readonly"));
    assert!(body.contains(r#"<option value="retag" selected>"#));
    assert!(!body.contains(r#"<option value="custom""#));
    assert!(!body.contains("Medaille löschen"));

    for form in [&[][..], &[("confirmed", "1")][..]] {
        let response = post(&app, &admin, &delete, form).await;

        assert_eq!(StatusCode::SEE_OTHER, response.status());
        assert_eq!(
            Some(serde_json::json!("System-Medaillen können nicht gelöscht werden.")),
            super::flash(&app.store, &response).await
        );
    }

    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM badges WHERE badge_id = $1")
        .bind(badge.badge_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(1, remaining);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_deletes_badge_after_confirmation(pool: PgPool) {
    let admin = admin(&pool).await;
    let badge = BadgeBuilder::new().name("Alt").slug("alt").create(&pool).await;
    BadgeUserBuilder::new().badge(&badge).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/badges/{}/delete", badge.badge_id);

    let list = super::body_text(get(&app, &admin, "/admin/badges").await).await;

    assert!(list.contains(&format!(r#"action="http://localhost:4001{path}""#)));
    assert!(list.contains(r#"data-confirm="Medaille wirklich löschen?""#));

    let confirm = post(&app, &admin, &path, &[]).await;

    assert_eq!(StatusCode::OK, confirm.status());

    let confirm = super::body_text(confirm).await;

    assert!(confirm.contains("Ein Benutzer verliert diese Medaille"));
    assert!(confirm.contains(r#"<input type="hidden" name="confirmed" value="1">"#));

    let response = post(&app, &admin, &path, &[("confirmed", "1")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/badges"), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Die Medaille „Alt“ wurde gelöscht.")),
        super::flash(&app.store, &response).await
    );

    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM badges WHERE badge_id = $1")
        .bind(badge.badge_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(0, remaining);
}
