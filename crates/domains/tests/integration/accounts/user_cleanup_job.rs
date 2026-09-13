use cf_domains::accounts::UserCleanupJob;
use cf_fixtures::{MessageBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{days_ago, queued_deletions};

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deletes_users_without_messages_and_users_ignoring_the_warning(db: PgPool) {
    let without_messages = UserBuilder::new().last_visit(days_ago(31)).create(&db).await;
    let warned_long_ago = UserBuilder::new()
        .last_visit(days_ago(400))
        .inactivity_notification_sent_at(days_ago(31))
        .create(&db)
        .await;
    let with_message = UserBuilder::new().last_visit(days_ago(31)).create(&db).await;
    UserBuilder::new().last_visit(days_ago(10)).create(&db).await;
    let warned_recently = UserBuilder::new()
        .last_visit(days_ago(400))
        .inactivity_notification_sent_at(days_ago(10))
        .create(&db)
        .await;

    for user in [&warned_long_ago, &with_message, &warned_recently] {
        MessageBuilder::new().user_id(user.user_id).create(&db).await;
    }

    UserCleanupJob
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<UserCleanupJob>())
        .await
        .expect("job should succeed");

    assert_eq!(vec![without_messages.user_id, warned_long_ago.user_id], queued_deletions(&db).await);
}
