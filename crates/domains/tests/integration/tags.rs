use cf_fixtures::{MessageBuilder, MessageTagBuilder, TagBuilder, ThreadBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn num_messages(db: &PgPool, tag_id: i64) -> i64 {
    sqlx::query_scalar("SELECT num_messages FROM tags WHERE tag_id = $1")
        .bind(tag_id)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
async fn num_messages_counts_only_visible_messages(db: PgPool) {
    let css = TagBuilder::new().tag_name("css").create(&db).await;
    let visible = ThreadBuilder::new().create(&db).await;
    let draft = ThreadBuilder::new()
        .message(MessageBuilder::new().draft(true))
        .create(&db)
        .await;

    for thread in [&visible, &draft] {
        MessageTagBuilder::new()
            .tag(&css)
            .message_id(thread.message_id)
            .create(&db)
            .await;
    }

    assert_eq!(1, num_messages(&db, css.tag_id).await);

    sqlx::query("UPDATE messages SET deleted = true WHERE message_id = $1")
        .bind(visible.message_id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(0, num_messages(&db, css.tag_id).await);

    sqlx::query("UPDATE messages SET deleted = false WHERE message_id = $1")
        .bind(visible.message_id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(1, num_messages(&db, css.tag_id).await);

    sqlx::query("DELETE FROM threads WHERE thread_id = $1")
        .bind(visible.thread_id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(0, num_messages(&db, css.tag_id).await);
}
