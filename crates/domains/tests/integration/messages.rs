use cf_domains::messages::{self, UnreadCount};
use cf_domains::visibility::Visibility;
use cf_fixtures::{
    ForumBuilder, InterestingMessageBuilder, InvisibleThreadBuilder, MessageBuilder, ReadMessageBuilder,
    SubscriptionBuilder, ThreadBuilder, UserBuilder,
};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn hours_ago(hours: i64) -> DateTime {
    (Timestamp::now() - SignedDuration::from_hours(hours))
        .to_zoned(TimeZone::UTC)
        .datetime()
        .into()
}

#[sqlx::test(migrations = "../../migrations")]
async fn list_for_threads_returns_messages_of_given_threads_in_order(db: PgPool) {
    let first = ThreadBuilder::new().created_at(hours_ago(3)).create(&db).await;
    let answer = MessageBuilder::new()
        .thread(&first)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    let second = ThreadBuilder::new().created_at(hours_ago(2)).create(&db).await;
    ThreadBuilder::new().create(&db).await;

    let vis = Visibility::new();
    let messages = messages::list_for_threads(&[first.thread_id, second.thread_id], &vis, &db)
        .await
        .unwrap();

    let ids: Vec<i64> = messages.iter().map(|m| m.message_id).collect();
    assert_eq!(vec![first.message_id, answer.message_id, second.message_id], ids);
}

#[sqlx::test(migrations = "../../migrations")]
async fn list_for_threads_hides_deleted_messages_and_foreign_drafts(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().created_at(hours_ago(3)).create(&db).await;

    MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;
    let own_draft = MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .draft(true)
        .created_at(hours_ago(1))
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
        ..Default::default()
    };
    let messages = messages::list_for_threads(&[thread.thread_id], &vis, &db)
        .await
        .unwrap();

    let ids: Vec<i64> = messages.iter().map(|m| m.message_id).collect();
    assert_eq!(vec![thread.message_id, own_draft.message_id], ids);
}

#[sqlx::test(migrations = "../../migrations")]
async fn list_for_threads_loads_user_states(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().created_at(hours_ago(2)).create(&db).await;
    MessageBuilder::new()
        .thread(&thread)
        .created_at(hours_ago(1))
        .create(&db)
        .await;

    ReadMessageBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&db)
        .await;
    SubscriptionBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&db)
        .await;
    InterestingMessageBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&db)
        .await;

    let vis = Visibility {
        user_id: Some(user.user_id),
        ..Default::default()
    };
    let messages = messages::list_for_threads(&[thread.thread_id], &vis, &db)
        .await
        .unwrap();

    let root = &messages[0];
    assert!(root.is_read);
    assert!(root.is_subscribed);
    assert!(root.is_interesting);

    let answer = &messages[1];
    assert!(!answer.is_read);
    assert!(!answer.is_subscribed);
    assert!(!answer.is_interesting);
}

#[sqlx::test(migrations = "../../migrations")]
async fn count_unread_by_forum_counts_only_relevant_unread_messages(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let empty_forum = ForumBuilder::new().create(&db).await;

    let partly_read = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(2))
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&partly_read)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&partly_read)
        .deleted(true)
        .create(&db)
        .await;
    ReadMessageBuilder::new()
        .user(&user)
        .message_id(partly_read.message_id)
        .create(&db)
        .await;

    ThreadBuilder::new().forum(&forum).create(&db).await;
    ThreadBuilder::new().forum(&forum).archived(true).create(&db).await;

    let invisible = ThreadBuilder::new().forum(&forum).create(&db).await;
    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&invisible)
        .create(&db)
        .await;

    let vis = Visibility {
        forum_ids: vec![forum.forum_id, empty_forum.forum_id],
        user_id: Some(user.user_id),
        ..Default::default()
    };
    let counts = messages::count_unread_by_forum(&vis, &db).await.unwrap();

    assert_eq!(1, counts.len());
    assert_eq!(
        UnreadCount {
            threads: 2,
            messages: 2
        },
        counts[&forum.forum_id]
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn count_unread_by_forum_is_empty_for_anonymous_users(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    ThreadBuilder::new().forum(&forum).create(&db).await;

    let vis = Visibility {
        forum_ids: vec![forum.forum_id],
        ..Default::default()
    };
    let counts = messages::count_unread_by_forum(&vis, &db).await.unwrap();

    assert!(counts.is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
async fn mark_messages_read_returns_only_newly_marked_ids(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let read = MessageBuilder::new().thread(&thread).create(&db).await;
    let unread = MessageBuilder::new().thread(&thread).create(&db).await;
    ReadMessageBuilder::new()
        .user(&user)
        .message_id(read.message_id)
        .create(&db)
        .await;

    let marked = messages::mark_messages_read(&[read.message_id, unread.message_id], user.user_id, &db)
        .await
        .unwrap();

    assert_eq!(vec![unread.message_id], marked);
}

#[sqlx::test(migrations = "../../migrations")]
async fn mark_messages_read_with_empty_list_marks_nothing(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    let marked = messages::mark_messages_read(&[], user.user_id, &db).await.unwrap();

    assert!(marked.is_empty());
}
