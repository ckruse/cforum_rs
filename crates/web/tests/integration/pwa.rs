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

use axum::http::{StatusCode, header};
use cf_domains::forums::ForumType;
use cf_domains::groups::AccessLevel;
use cf_domains::notifications::ObjectType;
use cf_domains::push;
use cf_fixtures::{
    ForumBuilder, MessageBuilder, NotificationBuilder, PushSubscriptionBuilder, ThreadBuilder, UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn serves_web_app_manifest(pool: PgPool) {
    let app = App::new(pool).await;
    let response = cf_fixtures::get("/manifest.webmanifest").send(&app.router).await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(
        Some("application/manifest+json"),
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn offline_page_contains_no_user_data(pool: PgPool) {
    let user = UserBuilder::new().username("Offlinerin").create(&pool).await;
    let app = App::new(pool).await;
    let cookie = super::session_cookie(super::logged_in_session(&app.store, &user).await);

    let response = cf_fixtures::get("/offline").cookie(cookie).send(&app.router).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(!body.contains("Offlinerin"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn host_forums_do_not_link_the_manifest(pool: PgPool) {
    let host = "blog.localhost:4001";

    ForumBuilder::new()
        .slug("weblog")
        .forum_type(ForumType::Blog)
        .host(host)
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get("/").header(header::HOST, host).send(&app.router).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("weblog"));
    assert!(!body.contains(r#"rel="manifest""#));
}

async fn push_app(pool: PgPool) -> App {
    let mut config = cf_fixtures::config();
    config.push = Some(cf_fixtures::push_config());

    App::with_config(pool, config).await
}

fn subscription(endpoint: &str) -> serde_json::Value {
    serde_json::json!({
        "endpoint": endpoint,
        "expirationTime": null,
        "keys": { "p256dh": cf_fixtures::TEST_P256DH, "auth": cf_fixtures::TEST_AUTH },
    })
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn subscribes_and_unsubscribes_a_device(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = push_app(pool.clone()).await;
    let cookie = super::session_cookie(super::logged_in_session(&app.store, &user).await);
    let endpoint = "https://fcm.googleapis.com/fcm/send/device";

    let response = cf_fixtures::post("/push/subscriptions")
        .cookie(cookie.clone())
        .header(header::USER_AGENT, "Mozilla/5.0 (Android 15; Mobile; rv:146.0) Gecko/146.0 Firefox/146.0")
        .json(&subscription(endpoint))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::NO_CONTENT, response.status());

    let devices = push::list(user.user_id, &pool).await.unwrap_or_default();

    assert_eq!(vec![endpoint], devices.iter().map(|d| d.endpoint.as_str()).collect::<Vec<_>>());

    let response = cf_fixtures::post("/push/subscriptions/unsubscribe")
        .cookie(cookie)
        .json(&serde_json::json!({ "endpoint": endpoint }))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::NO_CONTENT, response.status());
    assert!(!push::has_subscriptions(user.user_id, &pool).await.unwrap_or(true));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn logout_deactivates_devices_registered_in_the_session(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let elsewhere = PushSubscriptionBuilder::new().user(&user).create(&pool).await;
    let app = push_app(pool.clone()).await;
    let cookie = super::session_cookie(super::logged_in_session(&app.store, &user).await);

    let response = cf_fixtures::post("/push/subscriptions")
        .cookie(cookie.clone())
        .json(&subscription("https://fcm.googleapis.com/fcm/send/device"))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::NO_CONTENT, response.status());

    let response = cf_fixtures::post("/logout").cookie(cookie).send(&app.router).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        vec![elsewhere.push_subscription_id],
        push::subscription_ids(user.user_id, &pool).await.unwrap_or_default()
    );
    assert_eq!(2, push::list(user.user_id, &pool).await.unwrap_or_default().len());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn logout_deactivates_the_submitted_endpoint(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let device = PushSubscriptionBuilder::new().user(&user).create(&pool).await;
    let app = push_app(pool.clone()).await;
    let cookie = super::session_cookie(super::logged_in_session(&app.store, &user).await);

    let response = cf_fixtures::post("/logout")
        .cookie(cookie)
        .form(&[("push_endpoint", &device.endpoint)])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert!(
        push::subscription_ids(user.user_id, &pool)
            .await
            .unwrap_or_default()
            .is_empty()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reactivates_only_own_devices(pool: PgPool) {
    let owner = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;
    let device = PushSubscriptionBuilder::new()
        .user(&owner)
        .deactivated_at(jiff::civil::date(2026, 12, 1).at(12, 0, 0, 0))
        .create(&pool)
        .await;
    let app = push_app(pool.clone()).await;
    let request = serde_json::json!({ "endpoint": device.endpoint });

    let other_cookie = super::session_cookie(super::logged_in_session(&app.store, &other).await);
    let response = cf_fixtures::post("/push/subscriptions/reactivate")
        .cookie(other_cookie)
        .json(&request)
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
    assert!(
        push::subscription_ids(owner.user_id, &pool)
            .await
            .unwrap_or_default()
            .is_empty()
    );

    let owner_cookie = super::session_cookie(super::logged_in_session(&app.store, &owner).await);
    let response = cf_fixtures::post("/push/subscriptions/reactivate")
        .cookie(owner_cookie)
        .json(&request)
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::NO_CONTENT, response.status());
    assert_eq!(
        vec![device.push_subscription_id],
        push::subscription_ids(owner.user_id, &pool).await.unwrap_or_default()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn rejects_invalid_subscriptions(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = push_app(pool.clone()).await;
    let cookie = super::session_cookie(super::logged_in_session(&app.store, &user).await);

    let response = cf_fixtures::post("/push/subscriptions")
        .cookie(cookie)
        .json(&subscription("https://intranet.example.org/x"))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    assert!(!push::has_subscriptions(user.user_id, &pool).await.unwrap_or(true));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn subscribing_needs_a_login_and_configuration(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;

    let app = push_app(pool.clone()).await;
    let response = cf_fixtures::post("/push/subscriptions")
        .json(&subscription("https://fcm.googleapis.com/fcm/send/a"))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());

    let app = App::new(pool.clone()).await;
    let cookie = super::session_cookie(super::logged_in_session(&app.store, &user).await);
    let response = cf_fixtures::post("/push/subscriptions")
        .cookie(cookie)
        .json(&subscription("https://fcm.googleapis.com/fcm/send/a"))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn settings_list_and_remove_own_devices(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;
    let device = PushSubscriptionBuilder::new()
        .user(&user)
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0")
        .create(&pool)
        .await;
    let foreign = PushSubscriptionBuilder::new().user(&other).create(&pool).await;

    let app = push_app(pool.clone()).await;
    let cookie = super::session_cookie(super::logged_in_session(&app.store, &user).await);

    let page = cf_fixtures::get(&format!("/users/{}/edit", user.user_id))
        .cookie(cookie.clone())
        .send(&app.router)
        .await;
    let body = super::body_text(page).await;

    assert!(body.contains(r#"<section id="push""#));
    assert!(body.contains("Edge auf Windows"));
    assert!(!body.contains(&foreign.endpoint));

    let response = cf_fixtures::post(&format!("/push/subscriptions/{}/delete", foreign.push_subscription_id))
        .cookie(cookie.clone())
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());

    let response = cf_fixtures::post(&format!("/push/subscriptions/{}/delete", device.push_subscription_id))
        .cookie(cookie)
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert!(!push::has_subscriptions(user.user_id, &pool).await.unwrap_or(true));
    assert!(push::has_subscriptions(other.user_id, &pool).await.unwrap_or(false));
}

fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(20, 10)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap_or_default();
    out.into_inner()
}

async fn writable_forum(pool: &PgPool) {
    ForumBuilder::new()
        .slug("technik")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(pool)
        .await;
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn share_target_prefills_a_new_thread(pool: PgPool) {
    writable_forum(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;
    let cookie = super::session_cookie(super::logged_in_session(&app.store, &user).await);

    let response = cf_fixtures::post("/share")
        .cookie(cookie)
        .header("sec-fetch-site", "none")
        .multipart_form(
            &[
                ("title", "Flexbox-Frage"),
                ("text", "Schau mal"),
                ("url", "https://example.org/flex"),
            ],
            &[("image", "screenshot.png", &png())],
        )
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());
    assert!(super::set_cookie(&response, super::NEW_THREAD_FORM).is_some());

    let body = super::body_text(response).await;

    assert!(body.contains(r#"value="Flexbox-Frage""#));
    assert!(body.contains("Schau mal"));
    assert!(body.contains("https://example.org/flex"));
    assert!(body.contains("![](http://localhost:4001/images/"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn share_target_reports_unusable_images(pool: PgPool) {
    writable_forum(&pool).await;
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/share")
        .multipart_form(&[("text", "Hallo")], &[("image", "kaputt.png", b"kein Bild")])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("Hallo"));
    assert!(!body.contains("![]("));
    assert!(body.contains("has-error"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn share_target_needs_a_writable_forum(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/share")
        .multipart_form(&[("text", "Hallo")], &[])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn push_read_handles_all_notifications_of_the_thread(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let forum = ForumBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let message = MessageBuilder::new().thread(&thread).create(&pool).await;
    let mut grouped = Vec::new();

    for _ in 0..2 {
        let notification = NotificationBuilder::new()
            .recipient(&user)
            .oid(message.message_id)
            .otype(ObjectType::MessageAnswer)
            .create(&pool)
            .await;

        grouped.push(notification.notification_id);
    }

    NotificationBuilder::new().recipient(&user).create(&pool).await;
    let app = push_app(pool.clone()).await;
    let cookie = super::session_cookie(super::logged_in_session(&app.store, &user).await);

    let response = cf_fixtures::post("/push/read")
        .cookie(cookie)
        .json(&serde_json::json!({ "target": { "notification": grouped[1] } }))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(r#"{"badge":1}"#, super::body_text(response).await);
}
