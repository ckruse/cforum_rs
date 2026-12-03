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
use cf_domains::accounts::User;
use cf_domains::notifications::Notification;
use cf_fixtures::{NotificationBuilder, OptionsBuilder, SettingsBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

async fn read_states(pool: &PgPool, user: &User) -> Vec<(i64, bool)> {
    sqlx::query_as(
        "SELECT notification_id, is_read FROM notifications WHERE recipient_id = $1 ORDER BY notification_id",
    )
    .bind(user.user_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn notification(pool: &PgPool, user: &User, path: &str) -> Notification {
    NotificationBuilder::new().recipient(user).path(path).create(pool).await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn is_forbidden_for_anonymous_users(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/notifications").send(&app.router).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn lists_only_own_notifications(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;
    NotificationBuilder::new()
        .recipient(&user)
        .subject("meine Benachrichtigung")
        .create(&pool)
        .await;
    NotificationBuilder::new()
        .recipient(&other)
        .subject("fremde Benachrichtigung")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let response = super::get_as(&app, &user, "/notifications").await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("meine Benachrichtigung"));
    assert!(!body.contains("fremde Benachrichtigung"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_deletes_notification_and_redirects_to_its_path(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let shown = notification(&pool, &user, "http://localhost:4001/badges/foo").await;
    let app = App::new(pool.clone()).await;

    let response = super::get_as(&app, &user, &format!("/notifications/{}", shown.notification_id)).await;

    assert_eq!(Some("http://localhost:4001/badges/foo"), super::location(&response));
    assert!(read_states(&pool, &user).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_marks_read_when_deleting_is_disabled(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(OptionsBuilder::new().delete_read_notifications(Some(false)).build())
        .create(&pool)
        .await;
    let shown = notification(&pool, &user, "/badges/foo").await;
    let app = App::new(pool.clone()).await;

    let response = super::get_as(&app, &user, &format!("/notifications/{}", shown.notification_id)).await;

    assert_eq!(Some("/badges/foo"), super::location(&response));
    assert_eq!(vec![(shown.notification_id, true)], read_states(&pool, &user).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_does_not_redirect_to_foreign_hosts(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let shown = notification(&pool, &user, "//evil.example/").await;
    let app = App::new(pool).await;

    let response = super::get_as(&app, &user, &format!("/notifications/{}", shown.notification_id)).await;

    assert_eq!(Some("http://localhost:4001/notifications"), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn actions_on_foreign_notifications_are_not_found(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;
    let foreign = NotificationBuilder::new()
        .recipient(&other)
        .read(true)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    for action in ["unread", "delete"] {
        let path = format!("/notifications/{}/{action}", foreign.notification_id);
        let response = super::post_as(&app, &user, &path, &[]).await;

        assert_eq!(StatusCode::NOT_FOUND, response.status());
    }

    assert_eq!(vec![(foreign.notification_id, true)], read_states(&pool, &other).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn batch_marks_only_selected_notifications_read(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let selected = NotificationBuilder::new().recipient(&user).create(&pool).await;
    let unselected = NotificationBuilder::new().recipient(&user).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let id = selected.notification_id.to_string();

    let response = super::post_as(
        &app,
        &user,
        "/notifications/batch",
        &[("batch", "mark_read:selected"), ("notifications", &id), ("p", "1")],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        vec![(selected.notification_id, true), (unselected.notification_id, false)],
        read_states(&pool, &user).await
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn batch_deletes_all_only_after_confirmation(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;
    NotificationBuilder::new().recipient(&user).create(&pool).await;
    NotificationBuilder::new().recipient(&other).create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = super::post_as(&app, &user, "/notifications/batch", &[("batch", "delete:all")]).await;

    assert_eq!(StatusCode::OK, response.status());
    assert!(
        super::body_text(response)
            .await
            .contains("name=\"confirmed\" value=\"1\"")
    );
    assert_eq!(1, read_states(&pool, &user).await.len());

    super::post_as(&app, &user, "/notifications/batch", &[("batch", "delete:all"), ("confirmed", "1")]).await;

    assert!(read_states(&pool, &user).await.is_empty());
    assert_eq!(1, read_states(&pool, &other).await.len());
}
