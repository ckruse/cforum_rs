use cf_fixtures::UserBuilder;
use cf_jobs::{Job, JobStatus, Model, WorkerError, WorkerJob};
use cf_web::jobs::users::ResetPasswordMailerJob;
use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn job_model() -> Model {
    let now = Timestamp::now().to_sqlx();

    Model {
        id: 1,
        job_name: ResetPasswordMailerJob::NAME.to_owned(),
        queue: ResetPasswordMailerJob::QUEUE.to_owned(),
        payload: serde_json::Value::Null,
        status: JobStatus::Running,
        attempts: 1,
        max_attempts: 5,
        run_at: now,
        started_at: Some(now),
        errors: Vec::new(),
        finished_at: None,
        dedup_key: None,
        inserted_at: now,
        updated_at: now,
    }
}

fn mailer(user_id: i64) -> ResetPasswordMailerJob {
    ResetPasswordMailerJob {
        user_id,
        token: "abc123".to_owned(),
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn sends_reset_mail_with_link(pool: PgPool) {
    let user = UserBuilder::new()
        .username("luke")
        .email("luke@example.org")
        .create(&pool)
        .await;
    let state = cf_fixtures::app_state(pool).await;

    mailer(user.user_id)
        .execute(state.clone(), &job_model())
        .await
        .expect("mail should be sent");

    let sent = state.outbox.sent();
    let url = cf_paths::password_reset_mail_url(&state.config, "abc123");

    assert_eq!(1, sent.len());
    assert_eq!("luke@example.org", sent[0].to_email);
    assert_eq!("luke", sent[0].to_name);
    assert_eq!("Ihr Link um das Passwort zurückzusetzen", sent[0].subject);
    assert!(sent[0].text.contains(&url), "{}", sent[0].text);
    assert!(sent[0].html.contains(&url), "{}", sent[0].html);
}

#[sqlx::test(migrations = "../../migrations")]
async fn classifies_errors(pool: PgPool) {
    let without_email = UserBuilder::new().create(&pool).await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    let permanent = [("unknown user", -1), ("no email", without_email.user_id)];

    for (case, user_id) in permanent {
        let result = mailer(user_id).execute(state.clone(), &job_model()).await;
        assert!(matches!(result, Err(WorkerError::Permanent(_))), "{case}: {result:?}");
    }

    pool.close().await;
    let result = mailer(without_email.user_id).execute(state.clone(), &job_model()).await;
    assert!(matches!(result, Err(WorkerError::Retry(_))), "closed pool: {result:?}");

    assert!(state.outbox.sent().is_empty());
}
