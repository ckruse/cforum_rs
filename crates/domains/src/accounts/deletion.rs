use cf_core::CoreError;
use cf_jobs::EnqueueOpts;
use sqlx::{Connection, PgConnection};

mod delete_user_job;

pub use delete_user_job::DeleteUserJob;

pub async fn delete_user(user_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
    let mut tx = db.begin().await?;

    sqlx::query!(
        "UPDATE users SET active = false, in_deletion = true, session_version = session_version + 1 WHERE user_id = $1",
        user_id
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!("DELETE FROM remember_tokens WHERE user_id = $1", user_id)
        .execute(&mut *tx)
        .await?;

    cf_jobs::enqueue(DeleteUserJob { user_id }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    Ok(())
}
