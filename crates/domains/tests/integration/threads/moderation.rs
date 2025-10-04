use cf_domains::threads::moderation;
use cf_fixtures::{ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn state(thread_id: i64, db: &PgPool) -> (bool, bool) {
    sqlx::query_as("SELECT sticky, COALESCE(flags->>'no-archive' = 'yes', false) FROM threads WHERE thread_id = $1")
        .bind(thread_id)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn audits(thread_id: i64, act: &str, db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM auditing WHERE relation = 'threads' AND relid = $1 AND act = $2")
        .bind(thread_id)
        .bind(act)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
async fn stick_and_unstick_toggle_sticky_and_audit(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    moderation::stick(&thread, moderator.user_id, &mut conn).await.unwrap();
    assert_eq!(state(thread.thread_id, &db).await, (true, false));

    moderation::unstick(&thread, moderator.user_id, &mut conn)
        .await
        .unwrap();
    assert_eq!(state(thread.thread_id, &db).await, (false, false));

    assert_eq!(audits(thread.thread_id, "sticky", &db).await, 1);
    assert_eq!(audits(thread.thread_id, "unsticky", &db).await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn forbid_and_allow_archive_toggle_flag_and_audit(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    moderation::forbid_archive(&thread, moderator.user_id, &mut conn)
        .await
        .unwrap();
    assert_eq!(state(thread.thread_id, &db).await, (false, true));

    moderation::allow_archive(&thread, moderator.user_id, &mut conn)
        .await
        .unwrap();
    assert_eq!(state(thread.thread_id, &db).await, (false, false));

    assert_eq!(audits(thread.thread_id, "no-archive-yes", &db).await, 1);
    assert_eq!(audits(thread.thread_id, "no-archive-no", &db).await, 1);
}
