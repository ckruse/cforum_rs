use cf_domains::accounts;
use cf_fixtures::{NotificationBuilder, PrivMessageBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
async fn load_authors_returns_requested_users(db: PgPool) {
    let alice = UserBuilder::new()
        .username("alice")
        .admin(true)
        .score(42)
        .avatar_file_name("alice.png")
        .create(&db)
        .await;
    let bob = UserBuilder::new().username("bob").create(&db).await;
    UserBuilder::new().username("carol").create(&db).await;

    let authors = accounts::load_authors(&[alice.user_id, bob.user_id], &db)
        .await
        .unwrap();

    assert_eq!(2, authors.len());

    let author = &authors[&alice.user_id];
    assert_eq!(alice.user_id, author.user_id);
    assert_eq!("alice", author.username);
    assert!(author.admin);
    assert_eq!(42, author.score);
    assert_eq!(Some("alice.png"), author.avatar_file_name.as_deref());

    assert_eq!("bob", authors[&bob.user_id].username);
}

#[sqlx::test(migrations = "../../migrations")]
async fn load_authors_skips_users_in_deletion(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let deleted = UserBuilder::new().in_deletion(true).create(&db).await;

    let authors = accounts::load_authors(&[user.user_id, deleted.user_id], &db)
        .await
        .unwrap();

    assert!(authors.contains_key(&user.user_id));
    assert!(!authors.contains_key(&deleted.user_id));
}

#[sqlx::test(migrations = "../../migrations")]
async fn load_authors_with_empty_ids_returns_empty_map(db: PgPool) {
    UserBuilder::new().create(&db).await;

    let authors = accounts::load_authors(&[], &db).await.unwrap();

    assert!(authors.is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
async fn count_infos_counts_unread_notifications_and_mails_of_user(db: PgPool) {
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

    let counts = accounts::count_infos(user.user_id, &db).await.unwrap();

    assert_eq!(2, counts.notifications);
    assert_eq!(1, counts.mails);
}
