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

use axum::http::StatusCode;
use cf_domains::groups::PermissionType;
use cf_domains::{media, messages};
use cf_fixtures::{ForumBuilder, MediumBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_images_are_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let medium_id = MediumBuilder::new().create(&pool).await.medium_id;
    let app = App::new(pool).await;
    let show = format!("/admin/images/{medium_id}");
    let delete = format!("/admin/images/{medium_id}/delete");

    for path in ["/admin/images", show.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, super::get_as(&app, &user, path).await.status(), "GET {path}");
    }

    assert_eq!(
        StatusCode::FORBIDDEN,
        super::post_as(&app, &user, &delete, &[("confirmed", "1")])
            .await
            .status()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_lists_images(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let medium_id = MediumBuilder::new()
        .filename("listed.png")
        .create(&pool)
        .await
        .medium_id;
    let app = App::new(pool).await;

    let response = super::get_as(&app, &admin, "/admin/images").await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("listed.png"));
    assert!(body.contains(&format!(r#"href="http://localhost:4001/admin/images/{medium_id}""#)));
    assert!(body.contains(&format!(r#"action="http://localhost:4001/admin/images/{medium_id}/delete""#)));
    assert!(body.contains(r#"data-confirm="Bild wirklich löschen?""#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_sees_messages_using_the_image(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let forum = ForumBuilder::new()
        .standard_permission(PermissionType::Read)
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let message = MessageBuilder::new()
        .thread(&thread)
        .subject("Beitrag mit Bild")
        .create(&pool)
        .await;
    let medium_id = MediumBuilder::new().filename("used.png").create(&pool).await.medium_id;
    messages::add_image_references(message.message_id, &["used.png".to_owned()], &pool)
        .await
        .unwrap();
    let app = App::new(pool).await;

    let response = super::get_as(&app, &admin, &format!("/admin/images/{medium_id}")).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("Beitrag mit Bild"));
    assert!(body.contains(&format!(r#"action="http://localhost:4001/admin/images/{medium_id}/delete""#)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_deletes_image(pool: PgPool) {
    let admin = super::admin(&pool).await;
    let medium_id = MediumBuilder::new()
        .filename("deleted.png")
        .create(&pool)
        .await
        .medium_id;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/images/{medium_id}/delete");

    let confirm = super::post_as(&app, &admin, &path, &[]).await;

    assert_eq!(StatusCode::OK, confirm.status());

    let confirm = super::body_text(confirm).await;

    assert!(confirm.contains("Ja, Bild löschen"));
    assert!(confirm.contains(r#"<input type="hidden" name="confirmed" value="1">"#));
    assert!(media::get_image(medium_id, &pool).await.unwrap().is_some());

    let response = super::post_as(&app, &admin, &path, &[("confirmed", "1")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(super::location(&response), Some("http://localhost:4001/admin/images"));
    assert!(super::flash(&app.store, &response).await.is_some());
    assert!(media::get_image(medium_id, &pool).await.unwrap().is_none());
}
