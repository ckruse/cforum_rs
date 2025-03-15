use cf_domains::groups::PermissionType;
use cf_domains::paths;
use cf_domains::search::IndexMessageJob;
use cf_fixtures::{ForumBuilder, MessageBuilder, MessageTagBuilder, TagBuilder, ThreadBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[derive(Debug, PartialEq, sqlx::FromRow)]
struct StoredDocument {
    reference_id: Option<i64>,
    title: String,
    content: String,
    url: String,
    tags: Vec<String>,
}

async fn documents(db: &PgPool) -> Vec<StoredDocument> {
    sqlx::query_as("SELECT reference_id, title, content, url, tags FROM search_documents")
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
async fn indexes_messages_once(db: PgPool) {
    let forum = ForumBuilder::new()
        .name("SELFHTML")
        .standard_permission(PermissionType::Write)
        .create(&db)
        .await;
    let message = MessageBuilder::new()
        .subject("Flexbox")
        .content("Wie *zentriere* ich `<div>`?");
    let thread = ThreadBuilder::new().forum(&forum).message(message).create(&db).await;
    let tag = TagBuilder::new().tag_name("css").slug("css").create(&db).await;
    MessageTagBuilder::new()
        .tag(&tag)
        .message_id(thread.message_id)
        .create(&db)
        .await;

    let state = cf_fixtures::app_state(db.clone()).await;
    let job = IndexMessageJob {
        message_id: thread.message_id,
    };

    for _ in 0..2 {
        job.execute(state.clone(), &cf_fixtures::job_model::<IndexMessageJob>())
            .await
            .expect("message should be indexed");
    }

    let expected = StoredDocument {
        reference_id: Some(thread.message_id),
        title: "Flexbox".to_owned(),
        content: "Wie zentriere ich  div ?\n".to_owned(),
        url: paths::message_url(&state.config, Some(&forum), &thread, thread.message_id),
        tags: vec!["css".to_owned()],
    };

    assert_eq!(vec![expected], documents(&db).await);

    let forum_sections = state
        .search_sections()
        .iter()
        .filter(|section| section.forum_id == Some(forum.forum_id))
        .count();
    assert_eq!(1, forum_sections);
}

#[sqlx::test(migrations = "../../migrations")]
async fn uses_sections_created_after_startup(db: PgPool) {
    let forum = ForumBuilder::new()
        .name("SELFHTML")
        .standard_permission(PermissionType::Write)
        .create(&db)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let state = cf_fixtures::app_state(db.clone()).await;

    let section_id: i32 = sqlx::query_scalar(
        "INSERT INTO search_sections (name, position, forum_id, section_type) VALUES ($1, -1, $2, 'forum') RETURNING \
         search_section_id",
    )
    .bind(&forum.name)
    .bind(forum.forum_id)
    .fetch_one(&db)
    .await
    .unwrap();

    IndexMessageJob {
        message_id: thread.message_id,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<IndexMessageJob>())
    .await
    .expect("message should be indexed");

    let indexed: Vec<i32> = sqlx::query_scalar("SELECT search_section_id FROM search_documents")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(vec![section_id], indexed);
}
