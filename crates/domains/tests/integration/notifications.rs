use cf_domains::notifications::{self, Column, ObjectType};
use cf_fixtures::{NotificationBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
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

#[sqlx::test(migrations = "../../migrations")]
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

#[sqlx::test(migrations = "../../migrations")]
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

#[sqlx::test(migrations = "../../migrations")]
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
