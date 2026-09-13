use cf_domains::accounts::UserConfirmationMailerJob;
use cf_domains::{accounts, paths};
use cf_fixtures::UserBuilder;
use cf_jobs::{WorkerError, WorkerJob};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{registered_user, token_from};

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn sends_mail_with_working_confirmation_link(pool: PgPool) {
    let user = registered_user(&pool, "leia", "leia@example.org").await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    UserConfirmationMailerJob { user_id: user.user_id }
        .execute(state.clone(), &cf_fixtures::job_model::<UserConfirmationMailerJob>())
        .await
        .expect("mail should be sent");

    let sent = state.outbox.sent();
    assert_eq!(1, sent.len());
    assert_eq!("leia@example.org", sent[0].to_email);
    assert_eq!("leia", sent[0].to_name);

    let token = token_from(&sent[0].text);
    let url = paths::confirm_registration_url(&state.config, token);
    assert!(sent[0].text.contains(&url), "{}", sent[0].text);
    assert!(sent[0].html.contains(&url), "{}", sent[0].html);

    let confirmed = accounts::confirm_user(token, &pool).await.unwrap();
    assert!(confirmed.is_some_and(|user| user.is_confirmed()));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn retry_is_not_throttled(pool: PgPool) {
    let user = registered_user(&pool, "leia", "leia@example.org").await;
    let state = cf_fixtures::app_state(pool.clone()).await;
    let job = UserConfirmationMailerJob { user_id: user.user_id };

    for attempt in 1..=2 {
        job.execute(state.clone(), &cf_fixtures::job_model::<UserConfirmationMailerJob>())
            .await
            .unwrap_or_else(|e| panic!("attempt {attempt}: {e:?}"));
    }

    let sent = state.outbox.sent();
    assert_eq!(2, sent.len());

    assert!(
        accounts::confirm_user(token_from(&sent[0].text), &pool)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        accounts::confirm_user(token_from(&sent[1].text), &pool)
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn classifies_errors(pool: PgPool) {
    let confirmed = UserBuilder::new().email("luke@example.org").create(&pool).await;
    let without_email = UserBuilder::new().unconfirmed().create(&pool).await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    let permanent = [
        ("unknown user", -1),
        ("already confirmed", confirmed.user_id),
        ("no email", without_email.user_id),
    ];

    for (case, user_id) in permanent {
        let result = UserConfirmationMailerJob { user_id }
            .execute(state.clone(), &cf_fixtures::job_model::<UserConfirmationMailerJob>())
            .await;
        assert!(matches!(result, Err(WorkerError::Permanent(_))), "{case}: {result:?}");
    }

    pool.close().await;
    let result = UserConfirmationMailerJob {
        user_id: without_email.user_id,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<UserConfirmationMailerJob>())
    .await;
    assert!(matches!(result, Err(WorkerError::Retry(_))), "closed pool: {result:?}");

    assert!(state.outbox.sent().is_empty());
}
