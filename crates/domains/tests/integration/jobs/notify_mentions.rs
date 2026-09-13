use cf_domains::groups::PermissionType;
use cf_domains::messages::Flags;
use cf_domains::messages::jobs::NotifyMentionsJob;
use cf_fixtures::{ForumBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn notifies_only_newly_mentioned_users(pool: PgPool) {
    let forum = ForumBuilder::new()
        .standard_permission(PermissionType::Write)
        .create(&pool)
        .await;
    let author = UserBuilder::new().username("author").create(&pool).await;
    let known = UserBuilder::new().username("known").create(&pool).await;
    let new = UserBuilder::new().username("new").create(&pool).await;

    let flags = Flags {
        mentions: [&known, &new]
            .iter()
            .map(|user| (user.username.clone(), user.user_id, false))
            .collect(),
        no_answer_admin: None,
        no_answer: false,
        accepted: false,
        flagged: None,
        flagged_dup_url: None,
        reason: None,
        custom_reason: None,
    };

    let thread = ThreadBuilder::new()
        .forum(&forum)
        .message(
            MessageBuilder::new()
                .user_id(author.user_id)
                .author(&author.username)
                .flags(flags),
        )
        .create(&pool)
        .await;

    let state = cf_fixtures::app_state(pool.clone()).await;

    NotifyMentionsJob {
        message_id: thread.message_id,
        previous: vec![known.user_id],
    }
    .execute(state, &cf_fixtures::job_model::<NotifyMentionsJob>())
    .await
    .expect("notifications should be created");

    let notifications: Vec<(i64, String)> = sqlx::query_as("SELECT recipient_id, otype FROM notifications")
        .fetch_all(&pool)
        .await
        .unwrap();

    assert_eq!(vec![(new.user_id, "message:mention".to_owned())], notifications);
}
