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

use cf_domains::live::Live;
use cf_domains::notifications::{self, ObjectType};
use cf_domains::push::{self, DeliverPushJob, Payload, PushSubscriptionCleanupJob, PushTarget, SendPushJob};
use cf_fixtures::{
    ForumBuilder, MessageBuilder, NotificationBuilder, PrivMessageBuilder, PushSubscriptionBuilder, TEST_AUTH,
    TEST_P256DH, ThreadBuilder, UserBuilder,
};
use cf_jobs::WorkerJob;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn days_ago(days: i64) -> DateTime {
    (Timestamp::now() - SignedDuration::from_hours(24 * days))
        .to_zoned_datetime(TimeZone::UTC)
        .datetime()
        .into()
}

async fn jobs(name: &str, pool: &PgPool) -> Vec<serde_json::Value> {
    sqlx::query_scalar("SELECT payload FROM jobs WHERE job_name = $1 ORDER BY id")
        .bind(name)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn deliveries(pool: &PgPool) -> Vec<DeliverPushJob> {
    jobs("DeliverPushJob", pool)
        .await
        .into_iter()
        .map(|payload| serde_json::from_value(payload).unwrap())
        .collect()
}

async fn send(target: PushTarget, state: &cf_domains::AppState) {
    SendPushJob { target }
        .execute(state.clone(), &cf_fixtures::job_model::<SendPushJob>())
        .await
        .unwrap();
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn subscribe_moves_an_endpoint_to_the_new_user(pool: PgPool) {
    let alice = UserBuilder::new().create(&pool).await;
    let bob = UserBuilder::new().create(&pool).await;
    let endpoint = "https://fcm.googleapis.com/fcm/send/device";
    let mut conn = pool.acquire().await.unwrap();

    push::subscribe(alice.user_id, endpoint, TEST_P256DH, TEST_AUTH, Some("Firefox"), &mut conn)
        .await
        .unwrap();
    let id = push::subscribe(bob.user_id, endpoint, TEST_P256DH, &format!("{TEST_AUTH}=="), None, &mut conn)
        .await
        .unwrap();

    assert!(push::list(alice.user_id, &pool).await.unwrap().is_empty());

    let subscriptions = push::list(bob.user_id, &pool).await.unwrap();

    assert_eq!(vec![id], subscriptions.iter().map(|s| s.push_subscription_id).collect::<Vec<_>>());
    assert_eq!(TEST_AUTH, subscriptions[0].auth);
    assert_eq!(None, subscriptions[0].user_agent);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn subscribe_evicts_the_least_recently_used_devices(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let other = PushSubscriptionBuilder::new().create(&pool).await;
    let now = jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .datetime();
    let mut existing = Vec::new();

    for hours in 1..=20 {
        let subscription = PushSubscriptionBuilder::new()
            .user(&user)
            .last_used_at(now - jiff::SignedDuration::from_hours(hours))
            .create(&pool)
            .await;

        existing.push(subscription.push_subscription_id);
    }

    let mut conn = pool.acquire().await.unwrap();
    let id = push::subscribe(
        user.user_id,
        "https://fcm.googleapis.com/fcm/send/new",
        TEST_P256DH,
        TEST_AUTH,
        None,
        &mut conn,
    )
    .await
    .unwrap();

    let mut expected = existing[..19].to_vec();
    expected.push(id);
    expected.sort_unstable();

    assert_eq!(expected, push::subscription_ids(user.user_id, &pool).await.unwrap());
    assert!(push::get(other.push_subscription_id, &pool).await.unwrap().is_some());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn users_only_remove_their_own_subscriptions(pool: PgPool) {
    let alice = UserBuilder::new().create(&pool).await;
    let bob = UserBuilder::new().create(&pool).await;
    let subscription = PushSubscriptionBuilder::new().user(&alice).create(&pool).await;

    assert_eq!(
        0,
        push::unsubscribe(bob.user_id, &subscription.endpoint, &pool)
            .await
            .unwrap()
    );
    assert_eq!(
        0,
        push::delete(bob.user_id, subscription.push_subscription_id, &pool)
            .await
            .unwrap()
    );
    assert_eq!(
        1,
        push::delete(alice.user_id, subscription.push_subscription_id, &pool)
            .await
            .unwrap()
    );
    assert!(!push::has_subscriptions(alice.user_id, &pool).await.unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deactivate_many_only_deactivates_own_subscriptions(pool: PgPool) {
    let alice = UserBuilder::new().create(&pool).await;
    let bob = UserBuilder::new().create(&pool).await;
    let own = PushSubscriptionBuilder::new().user(&alice).create(&pool).await;
    let kept = PushSubscriptionBuilder::new().user(&alice).create(&pool).await;
    let foreign = PushSubscriptionBuilder::new().user(&bob).create(&pool).await;

    let deactivated =
        push::deactivate_many(alice.user_id, &[own.push_subscription_id, foreign.push_subscription_id], &pool)
            .await
            .unwrap();

    assert_eq!(1, deactivated);
    assert_eq!(vec![kept.push_subscription_id], push::subscription_ids(alice.user_id, &pool).await.unwrap());
    assert_eq!(vec![foreign.push_subscription_id], push::subscription_ids(bob.user_id, &pool).await.unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn cleanup_removes_long_deactivated_subscriptions(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    PushSubscriptionBuilder::new()
        .user(&user)
        .deactivated_at(days_ago(31))
        .create(&pool)
        .await;

    let recent = PushSubscriptionBuilder::new()
        .user(&user)
        .deactivated_at(days_ago(5))
        .create(&pool)
        .await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    PushSubscriptionCleanupJob
        .execute(state, &cf_fixtures::job_model::<PushSubscriptionCleanupJob>())
        .await
        .unwrap();

    let ids = push::list(user.user_id, &pool)
        .await
        .unwrap()
        .into_iter()
        .map(|subscription| subscription.push_subscription_id)
        .collect::<Vec<_>>();

    assert_eq!(vec![recent.push_subscription_id], ids);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn creating_a_notification_enqueues_a_push_for_subscribed_users(pool: PgPool) {
    let subscribed = UserBuilder::new().create(&pool).await;
    let unsubscribed = UserBuilder::new().create(&pool).await;
    PushSubscriptionBuilder::new().user(&subscribed).create(&pool).await;

    let mut config = cf_fixtures::config();
    config.push = Some(cf_fixtures::push_config());
    let mut conn = pool.acquire().await.unwrap();

    let id = notifications::create(subscribed.user_id, "Hallo", "/x", 1, ObjectType::Badge, &config, &mut conn)
        .await
        .unwrap();
    notifications::create(unsubscribed.user_id, "Hallo", "/x", 1, ObjectType::Badge, &config, &mut conn)
        .await
        .unwrap();

    assert_eq!(vec![serde_json::json!({ "target": { "notification": id } })], jobs("SendPushJob", &pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn send_push_fans_out_to_every_device(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let phone = PushSubscriptionBuilder::new().user(&user).create(&pool).await;
    let laptop = PushSubscriptionBuilder::new().user(&user).create(&pool).await;
    PushSubscriptionBuilder::new().create(&pool).await;

    let notification = NotificationBuilder::new()
        .recipient(&user)
        .subject("Neue Antwort auf „Flexbox“")
        .create(&pool)
        .await;
    NotificationBuilder::new().recipient(&user).create(&pool).await;
    NotificationBuilder::new()
        .recipient(&user)
        .read(true)
        .create(&pool)
        .await;

    let state = cf_fixtures::push_app_state(pool.clone()).await;
    send(PushTarget::Notification(notification.notification_id), &state).await;

    let url = format!("http://localhost:4001/notifications/{}", notification.notification_id);
    let expected = Payload {
        title: "SELFHTML Forum".to_owned(),
        body: "Neue Antwort auf „Flexbox“".to_owned(),
        url: url.clone(),
        tag: url,
        renotify: false,
        target: PushTarget::Notification(notification.notification_id),
        badge: 2,
    };

    let deliveries = deliveries(&pool).await;

    assert_eq!(
        vec![phone.push_subscription_id, laptop.push_subscription_id],
        deliveries
            .iter()
            .map(|job| job.push_subscription_id)
            .collect::<Vec<_>>()
    );
    assert!(
        deliveries
            .iter()
            .all(|job| job.payload == expected && job.user_id == user.user_id)
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn send_push_groups_notifications_by_thread(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    PushSubscriptionBuilder::new().user(&user).create(&pool).await;

    let forum = ForumBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let message = MessageBuilder::new()
        .thread(&thread)
        .subject("Flexbox")
        .create(&pool)
        .await;

    for _ in 0..2 {
        NotificationBuilder::new()
            .recipient(&user)
            .oid(message.message_id)
            .otype(ObjectType::MessageAnswer)
            .create(&pool)
            .await;
    }

    let latest = NotificationBuilder::new()
        .recipient(&user)
        .oid(message.message_id)
        .otype(ObjectType::MessageAnswer)
        .create(&pool)
        .await;

    let state = cf_fixtures::push_app_state(pool.clone()).await;
    send(PushTarget::Notification(latest.notification_id), &state).await;

    let payload = &deliveries(&pool).await[0].payload;

    assert_eq!(
        (format!("thread-{}", thread.thread_id), "3 neue Benachrichtigungen zu „Flexbox“", true),
        (payload.tag.clone(), payload.body.as_str(), payload.renotify)
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deliver_push_skips_subscriptions_that_changed_owner(pool: PgPool) {
    let alice = UserBuilder::new().create(&pool).await;
    let bob = UserBuilder::new().create(&pool).await;
    let subscription = PushSubscriptionBuilder::new().user(&alice).create(&pool).await;
    let mut conn = pool.acquire().await.unwrap();

    push::subscribe(bob.user_id, &subscription.endpoint, TEST_P256DH, TEST_AUTH, None, &mut conn)
        .await
        .unwrap();

    let state = cf_fixtures::push_app_state(pool.clone()).await;
    let job = DeliverPushJob {
        push_subscription_id: subscription.push_subscription_id,
        user_id: alice.user_id,
        payload: Payload {
            title: "SELFHTML Forum".to_owned(),
            body: "Neue private Nachricht".to_owned(),
            url: "http://localhost:4001/mails".to_owned(),
            tag: "mails".to_owned(),
            renotify: false,
            target: PushTarget::PrivMessage(1),
            badge: 1,
        },
    };

    job.execute(state, &cf_fixtures::job_model::<DeliverPushJob>())
        .await
        .unwrap();

    let moved = push::get(subscription.push_subscription_id, &pool)
        .await
        .unwrap()
        .unwrap();

    assert_eq!((bob.user_id, None), (moved.user_id, moved.last_used_at));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn send_push_announces_private_messages(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    PushSubscriptionBuilder::new().user(&user).create(&pool).await;

    let mail = PrivMessageBuilder::new()
        .owner(&user)
        .sender_name("Rolf")
        .subject("Treffen")
        .create(&pool)
        .await;

    let state = cf_fixtures::push_app_state(pool.clone()).await;
    send(PushTarget::PrivMessage(mail.priv_message_id), &state).await;

    let deliveries = deliveries(&pool).await;

    assert_eq!(1, deliveries.len());
    assert_eq!("Neue private Nachricht von Rolf: „Treffen“", deliveries[0].payload.body);
    assert!(
        deliveries[0]
            .payload
            .url
            .ends_with(&format!("/mails/{}#pm{}", mail.thread_id, mail.priv_message_id))
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn send_push_skips_read_notifications(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    PushSubscriptionBuilder::new().user(&user).create(&pool).await;
    let notification = NotificationBuilder::new()
        .recipient(&user)
        .read(true)
        .create(&pool)
        .await;

    let state = cf_fixtures::push_app_state(pool.clone()).await;
    send(PushTarget::Notification(notification.notification_id), &state).await;

    assert!(deliveries(&pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn send_push_skips_users_with_an_open_live_connection(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    PushSubscriptionBuilder::new().user(&user).create(&pool).await;
    let notification = NotificationBuilder::new().recipient(&user).create(&pool).await;

    let state = cf_fixtures::push_app_state(pool.clone()).await;
    let presence = state.live.connect(user.user_id);

    send(PushTarget::Notification(notification.notification_id), &state).await;
    assert!(deliveries(&pool).await.is_empty());

    drop(presence);

    send(PushTarget::Notification(notification.notification_id), &state).await;
    assert_eq!(1, deliveries(&pool).await.len());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn send_push_skips_inactive_users(pool: PgPool) {
    let user = UserBuilder::new().active(false).create(&pool).await;
    PushSubscriptionBuilder::new().user(&user).create(&pool).await;
    let notification = NotificationBuilder::new().recipient(&user).create(&pool).await;

    let state = cf_fixtures::push_app_state(pool.clone()).await;
    send(PushTarget::Notification(notification.notification_id), &state).await;

    assert!(deliveries(&pool).await.is_empty());
}

#[test]
fn presence_counts_every_connection() {
    let live = Live::new();

    let first = live.connect(1);
    let second = live.connect(1);

    assert!(live.is_online(1));
    assert!(!live.is_online(2));

    drop(first);
    assert!(live.is_online(1));

    drop(second);
    assert!(!live.is_online(1));
}

#[test]
fn ip_connections_are_capped() {
    let live = Live::new();

    let first = live.try_connect_ip("192.0.2.1", 2);
    let _second = live.try_connect_ip("192.0.2.1", 2);

    assert!(live.try_connect_ip("192.0.2.1", 2).is_none());
    assert!(live.try_connect_ip("192.0.2.2", 2).is_some());

    drop(first);
    assert!(live.try_connect_ip("192.0.2.1", 2).is_some());
}
