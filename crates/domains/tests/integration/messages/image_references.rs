use cf_domains::messages;
use cf_fixtures::{MessageBuilder, ThreadBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn medium(filename: &str, db: &PgPool) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO media (filename, orig_name, content_type, created_at, updated_at) VALUES ($1, $1, 'image/png', \
         NOW(), NOW()) RETURNING medium_id",
    )
    .bind(filename)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn references(db: &PgPool) -> Vec<(i64, i64)> {
    sqlx::query_as("SELECT message_id, medium_id FROM messages_media ORDER BY message_id, medium_id")
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
async fn adds_references_to_known_media(pool: PgPool) {
    let thread = ThreadBuilder::new().create(&pool).await;
    let first = medium("a.png", &pool).await;
    let second = medium("b.png", &pool).await;

    let filenames = ["a.png", "b.png", "a.png", "unknown.png"].map(String::from);
    messages::add_image_references(thread.message_id, &filenames, &pool)
        .await
        .unwrap();

    assert_eq!(vec![(thread.message_id, first), (thread.message_id, second)], references(&pool).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn deletes_references_of_one_message(pool: PgPool) {
    let thread = ThreadBuilder::new().create(&pool).await;
    let other = MessageBuilder::new().thread(&thread).create(&pool).await;
    let medium_id = medium("a.png", &pool).await;
    let filenames = ["a.png".to_owned()];

    messages::add_image_references(thread.message_id, &filenames, &pool)
        .await
        .unwrap();
    messages::add_image_references(other.message_id, &filenames, &pool)
        .await
        .unwrap();

    messages::delete_image_references(thread.message_id, &pool)
        .await
        .unwrap();

    assert_eq!(vec![(other.message_id, medium_id)], references(&pool).await);
}
