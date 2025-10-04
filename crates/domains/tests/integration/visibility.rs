use cf_domains::messages::Flags;
use cf_domains::threads::Thread;
use cf_domains::visibility::{Deleted, Visibility};
use cf_fixtures::{MessageBuilder, ThreadBuilder, UserBuilder};
use cf_query_builder as sql;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn visible_message_ids(thread: &Thread, vis: &Visibility, db: &PgPool) -> Vec<i64> {
    let query = sql::select()
        .select("m.message_id")
        .from("messages m")
        .and_where_with_args("m.thread_id = $n", vec![thread.thread_id])
        .unwrap();

    vis.restrict_messages(query, "m")
        .unwrap()
        .order_by("m.message_id")
        .into_query_scalar()
        .fetch_all(db)
        .await
        .unwrap()
}

fn deleted_with_reason() -> MessageBuilder {
    MessageBuilder::new().deleted(true).flags(Flags {
        reason: Some("spam".to_owned()),
        mentions: Vec::new(),
        no_answer_admin: None,
        no_answer: false,
        accepted: false,
        flagged: None,
        flagged_dup_url: None,
        custom_reason: None,
    })
}

#[sqlx::test(migrations = "../../migrations")]
async fn hides_deleted_messages_by_default(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;
    deleted_with_reason().thread(&thread).create(&db).await;

    let ids = visible_message_ids(&thread, &Visibility::new(), &db).await;

    assert_eq!(vec![thread.message_id], ids);
}

#[sqlx::test(migrations = "../../migrations")]
async fn shows_deleted_messages_with_reason_when_requested(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let other_thread = ThreadBuilder::new().create(&db).await;
    MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;
    let with_reason = deleted_with_reason().thread(&thread).create(&db).await;
    deleted_with_reason().thread(&other_thread).create(&db).await;

    let vis = Visibility {
        deleted: Deleted::ShowWithReason,
        forum_ids: Vec::new(),
        user_id: None,
        view_all: false,
    };
    let ids = visible_message_ids(&thread, &vis, &db).await;

    assert_eq!(vec![thread.message_id, with_reason.message_id], ids);
}

#[sqlx::test(migrations = "../../migrations")]
async fn shows_only_own_drafts(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let own_draft = MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .draft(true)
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&thread)
        .user_id(other.user_id)
        .draft(true)
        .create(&db)
        .await;

    let vis = Visibility {
        user_id: Some(user.user_id),
        forum_ids: Vec::new(),
        view_all: false,
        deleted: Deleted::Hide,
    };
    assert_eq!(vec![thread.message_id, own_draft.message_id], visible_message_ids(&thread, &vis, &db).await);

    assert_eq!(vec![thread.message_id], visible_message_ids(&thread, &Visibility::new(), &db).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn view_all_shows_everything(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let deleted = MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;
    let draft = MessageBuilder::new().thread(&thread).draft(true).create(&db).await;

    let vis = Visibility {
        view_all: true,
        forum_ids: Vec::new(),
        user_id: None,
        deleted: Deleted::Hide,
    };
    let ids = visible_message_ids(&thread, &vis, &db).await;

    assert_eq!(vec![thread.message_id, deleted.message_id, draft.message_id], ids);
}
