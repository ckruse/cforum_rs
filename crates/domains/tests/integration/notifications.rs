use cf_domains::notifications::{self, ObjectType};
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
