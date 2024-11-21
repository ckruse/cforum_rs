use cf_domains::messages::Flags;
use cf_domains::settings::OpenClose;
use cf_domains::threads::{self, Thread};
use cf_domains::visibility::Visibility;
use cf_fixtures::{
    ForumBuilder, InvisibleThreadBuilder, MessageBuilder, OpenedClosedThreadBuilder, ThreadBuilder, UserBuilder,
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

fn thread_ids(threads: &[Thread]) -> Vec<i64> {
    threads.iter().map(|t| t.thread_id).collect()
}

#[sqlx::test(migrations = "../../migrations")]
async fn latest_per_forum_limits_threads_per_forum(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let other_forum = ForumBuilder::new().create(&db).await;

    ThreadBuilder::new().forum(&forum).archived(true).create(&db).await;
    let newest = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    let older = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(3))
        .create(&db)
        .await;
    ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(5))
        .create(&db)
        .await;
    let other = ThreadBuilder::new()
        .forum(&other_forum)
        .created_at(hours_ago(2))
        .create(&db)
        .await;

    let vis = Visibility {
        forum_ids: vec![forum.forum_id, other_forum.forum_id],
        ..Default::default()
    };
    let threads = threads::latest_per_forum(&vis, 2, &db).await.unwrap();

    assert_eq!(vec![newest.thread_id, other.thread_id, older.thread_id], thread_ids(&threads));
}

#[sqlx::test(migrations = "../../migrations")]
async fn latest_per_forum_respects_user_thread_states(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let closed = ThreadBuilder::new().forum(&forum).create(&db).await;
    let invisible = ThreadBuilder::new().forum(&forum).create(&db).await;

    OpenedClosedThreadBuilder::new()
        .user(&user)
        .thread(&closed)
        .state(OpenClose::Closed)
        .create(&db)
        .await;
    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&invisible)
        .create(&db)
        .await;

    let vis = Visibility {
        forum_ids: vec![forum.forum_id],
        user_id: Some(user.user_id),
        ..Default::default()
    };
    let threads = threads::latest_per_forum(&vis, 10, &db).await.unwrap();

    assert_eq!(vec![closed.thread_id], thread_ids(&threads));
    assert_eq!(Some(OpenClose::Closed), threads[0].open_state);
}

#[sqlx::test(migrations = "../../migrations")]
async fn unanswered_returns_threads_without_visible_answers(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;

    let unanswered = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(1))
        .create(&db)
        .await;

    let answered = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(2))
        .create(&db)
        .await;
    MessageBuilder::new().thread(&answered).create(&db).await;

    let deleted_answer = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(3))
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&deleted_answer)
        .deleted(true)
        .create(&db)
        .await;

    ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().flags(Flags {
            no_answer: true,
            ..Default::default()
        }))
        .create(&db)
        .await;

    let vis = Visibility {
        forum_ids: vec![forum.forum_id],
        ..Default::default()
    };
    let threads = threads::unanswered(&vis, 10, &db).await.unwrap();

    assert_eq!(vec![unanswered.thread_id, deleted_answer.thread_id], thread_ids(&threads));
}

#[sqlx::test(migrations = "../../migrations")]
async fn list_by_tid_includes_archived_threads(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let current = ThreadBuilder::new()
        .forum(&forum)
        .tid(4711)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    let archived = ThreadBuilder::new()
        .forum(&forum)
        .tid(4711)
        .archived(true)
        .created_at(hours_ago(2))
        .create(&db)
        .await;
    ThreadBuilder::new().forum(&forum).tid(4712).create(&db).await;

    let vis = Visibility {
        forum_ids: vec![forum.forum_id],
        ..Default::default()
    };
    let threads = threads::list_by_tid(4711, &vis, &db).await.unwrap();

    assert_eq!(vec![current.thread_id, archived.thread_id], thread_ids(&threads));
}

#[sqlx::test(migrations = "../../migrations")]
async fn find_by_message_id_finds_thread_of_visible_message(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).create(&db).await;
    let deleted = MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;

    let vis = Visibility {
        forum_ids: vec![forum.forum_id],
        ..Default::default()
    };

    let found = threads::find_by_message_id(answer.message_id, &vis, &db).await.unwrap();
    assert_eq!(Some(thread.thread_id), found.map(|t| t.thread_id));

    let found = threads::find_by_message_id(deleted.message_id, &vis, &db)
        .await
        .unwrap();
    assert!(found.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
async fn load_messages_assigns_messages_and_authors_to_threads(db: PgPool) {
    let user = UserBuilder::new().username("alice").create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let first = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(2))
        .create(&db)
        .await;
    let answer = MessageBuilder::new()
        .thread(&first)
        .user_id(user.user_id)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    let second = ThreadBuilder::new().forum(&forum).create(&db).await;

    let vis = Visibility {
        forum_ids: vec![forum.forum_id],
        ..Default::default()
    };
    let mut threads = vec![first.clone(), second.clone()];
    threads::load_messages(&mut threads, &vis, &db).await.unwrap();

    assert_eq!(Some(first.message_id), threads[0].root().map(|m| m.message_id));
    assert_eq!(1, threads[0].answer_count());

    let loaded_answer = threads[0].newest_message().unwrap();
    assert_eq!(answer.message_id, loaded_answer.message_id);
    assert_eq!(Some("alice"), loaded_answer.user.as_ref().map(|u| u.username.as_str()));

    assert_eq!(Some(second.message_id), threads[1].root().map(|m| m.message_id));
    assert_eq!(0, threads[1].answer_count());
}
