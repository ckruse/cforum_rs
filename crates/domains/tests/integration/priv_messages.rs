use cf_domains::priv_messages;
use cf_fixtures::{PrivMessageBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
async fn count_mails_counts_read_and_unread_of_owner(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;

    PrivMessageBuilder::new().owner_id(user.user_id).create(&db).await;
    PrivMessageBuilder::new().owner_id(user.user_id).create(&db).await;
    PrivMessageBuilder::new()
        .owner_id(user.user_id)
        .read(true)
        .create(&db)
        .await;
    PrivMessageBuilder::new()
        .owner_id(other.user_id)
        .recipient_id(user.user_id)
        .create(&db)
        .await;

    let counts = priv_messages::count_mails(user.user_id, &db).await.unwrap();

    assert_eq!(2, counts.unread);
    assert_eq!(1, counts.read);
}
