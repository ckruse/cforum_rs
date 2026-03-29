use std::sync::Arc;

use cf_domains::accounts::{self, DeleteUserJob};
use cf_domains::auditing::Act;
use cf_domains::effects::Effects;
use cf_domains::live::Affected;
use cf_fixtures::UserBuilder;
use cf_jobs::WorkerJob;
use sqlx::PgPool;

async fn user_exists(user_id: i64, db: &PgPool) -> bool {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE user_id = $1)")
        .bind(user_id)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
async fn deletes_marked_user_and_invalidates_cache(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let state = cf_fixtures::app_state(db.clone()).await;

    let session_user = accounts::get_session_user(user.user_id, &db).await.unwrap().unwrap();
    state.users.insert(user.user_id, Arc::new(session_user)).await;

    let mut conn = db.acquire().await.unwrap();
    let effects = accounts::delete_user(user.user_id, Act::Destroy, None, &mut conn)
        .await
        .unwrap();

    assert_eq!(effects, Effects::new().access_changed(Affected::Users(vec![user.user_id])));

    DeleteUserJob { user_id: user.user_id }
        .execute(state.clone(), &cf_fixtures::job_model::<DeleteUserJob>())
        .await
        .expect("job should succeed");

    assert!(!user_exists(user.user_id, &db).await);
    assert!(state.users.get(&user.user_id).await.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
async fn keeps_user_not_marked_for_deletion(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    DeleteUserJob { user_id: user.user_id }
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<DeleteUserJob>())
        .await
        .expect("job should succeed");

    assert!(user_exists(user.user_id, &db).await);
}
