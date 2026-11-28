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

use cf_domains::accounts::User;
use cf_domains::notifications::{self, Column, ObjectType};
use cf_fixtures::{ForumBuilder, MessageBuilder, NotificationBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn count_notifications_counts_read_and_unread_of_recipient(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    NotificationBuilder::new().recipient(&user).create(&db).await;
    NotificationBuilder::new().recipient(&user).create(&db).await;
    NotificationBuilder::new().recipient(&user).read(true).create(&db).await;
    NotificationBuilder::new().create(&db).await;
    NotificationBuilder::new().read(true).create(&db).await;

    let counts = notifications::count_notifications(user.user_id, &db).await.unwrap();

    assert_eq!(2, counts.unread);
    assert_eq!(1, counts.read);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_for_objects_deletes_matching_notifications_of_recipient(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;

    NotificationBuilder::new()
        .recipient(&user)
        .oid(1)
        .otype(ObjectType::MessageAnswer)
        .create(&db)
        .await;
    NotificationBuilder::new()
        .recipient(&user)
        .oid(2)
        .otype(ObjectType::MessageMention)
        .create(&db)
        .await;
    NotificationBuilder::new()
        .recipient(&user)
        .oid(1)
        .otype(ObjectType::Badge)
        .create(&db)
        .await;
    NotificationBuilder::new()
        .recipient(&user)
        .oid(3)
        .otype(ObjectType::MessageAnswer)
        .create(&db)
        .await;
    NotificationBuilder::new()
        .recipient(&other)
        .oid(1)
        .otype(ObjectType::MessageAnswer)
        .create(&db)
        .await;

    let deleted = notifications::delete_for_objects(
        user.user_id,
        &[1, 2],
        &[ObjectType::MessageAnswer, ObjectType::MessageMention],
        &db,
    )
    .await
    .unwrap();

    assert_eq!(2, deleted);

    let user_counts = notifications::count_notifications(user.user_id, &db).await.unwrap();
    assert_eq!(2, user_counts.unread);

    let other_counts = notifications::count_notifications(other.user_id, &db).await.unwrap();
    assert_eq!(1, other_counts.unread);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_for_forums_deletes_notifications_of_readable_messages_in_forums(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let other_forum = ForumBuilder::new().create(&db).await;

    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).create(&db).await;
    let deleted = MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;
    let draft = MessageBuilder::new().thread(&thread).draft(true).create(&db).await;
    let archived = ThreadBuilder::new().forum(&forum).archived(true).create(&db).await;
    let foreign = ThreadBuilder::new().forum(&other_forum).create(&db).await;

    let notify = async |recipient: &User, oid: i64, otype: ObjectType| {
        NotificationBuilder::new()
            .recipient(recipient)
            .oid(oid)
            .otype(otype)
            .create(&db)
            .await
            .notification_id
    };

    notify(&user, thread.message_id, ObjectType::MessageMention).await;
    notify(&user, answer.message_id, ObjectType::MessageAnswer).await;
    let badge = notify(&user, answer.message_id, ObjectType::Badge).await;
    let of_deleted = notify(&user, deleted.message_id, ObjectType::MessageAnswer).await;
    let of_draft = notify(&user, draft.message_id, ObjectType::MessageAnswer).await;
    let of_archived = notify(&user, archived.message_id, ObjectType::MessageAnswer).await;
    let of_foreign = notify(&user, foreign.message_id, ObjectType::MessageAnswer).await;
    let of_other = notify(&other, answer.message_id, ObjectType::MessageAnswer).await;

    let count = notifications::delete_for_forums(
        user.user_id,
        &[forum.forum_id],
        &notifications::MESSAGE_NOTIFICATION_TYPES,
        &db,
    )
    .await
    .unwrap();

    assert_eq!(2, count);

    let mut remaining: Vec<i64> = sqlx::query_scalar("SELECT notification_id FROM notifications")
        .fetch_all(&db)
        .await
        .unwrap();
    remaining.sort_unstable();

    let mut expected = vec![badge, of_deleted, of_draft, of_archived, of_foreign, of_other];
    expected.sort_unstable();
    assert_eq!(expected, remaining);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_notifications_sorts_and_rejects_pages_out_of_range(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    let b = NotificationBuilder::new()
        .recipient(&user)
        .subject("b")
        .create(&db)
        .await;
    let a = NotificationBuilder::new()
        .recipient(&user)
        .subject("a")
        .create(&db)
        .await;
    NotificationBuilder::new().subject("fremd").create(&db).await;

    let mut conn = db.acquire().await.unwrap();

    let listed = notifications::list_notifications(user.user_id, Column::Subject, false, 1, 10, &mut conn)
        .await
        .unwrap()
        .unwrap();
    let ids = listed
        .notifications
        .iter()
        .map(|n| n.notification_id)
        .collect::<Vec<_>>();

    assert_eq!(vec![a.notification_id, b.notification_id], ids);
    assert_eq!(2, listed.total);

    let out_of_range = notifications::list_notifications(user.user_id, Column::Subject, false, 2, 10, &mut conn)
        .await
        .unwrap();

    assert!(out_of_range.is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn mark_read_and_delete_only_touch_notifications_of_recipient(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;

    let selected = NotificationBuilder::new().recipient(&user).create(&db).await;
    NotificationBuilder::new().recipient(&user).create(&db).await;
    let foreign = NotificationBuilder::new().recipient(&other).create(&db).await;

    let ids = [selected.notification_id, foreign.notification_id];
    let marked = notifications::mark_read(user.user_id, Some(&ids), true, &db)
        .await
        .unwrap();
    assert_eq!(1, marked);

    let counts = notifications::count_notifications(user.user_id, &db).await.unwrap();
    assert_eq!((1, 1), (counts.unread, counts.read));

    let deleted = notifications::delete(user.user_id, None, &db).await.unwrap();
    assert_eq!(2, deleted);

    let other_counts = notifications::count_notifications(other.user_id, &db).await.unwrap();
    assert_eq!(1, other_counts.unread);
}
