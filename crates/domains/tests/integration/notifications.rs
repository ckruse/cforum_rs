use cf_domains::notifications;
use cf_fixtures::{NotificationBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
async fn count_notifications_counts_read_and_unread_of_recipient(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;

    NotificationBuilder::new().recipient_id(user.user_id).create(&db).await;
    NotificationBuilder::new().recipient_id(user.user_id).create(&db).await;
    NotificationBuilder::new()
        .recipient_id(user.user_id)
        .read(true)
        .create(&db)
        .await;
    NotificationBuilder::new().recipient_id(other.user_id).create(&db).await;
    NotificationBuilder::new()
        .recipient_id(other.user_id)
        .read(true)
        .create(&db)
        .await;

    let counts = notifications::count_notifications(user.user_id, &db).await.unwrap();

    assert_eq!(2, counts.unread);
    assert_eq!(1, counts.read);
}
