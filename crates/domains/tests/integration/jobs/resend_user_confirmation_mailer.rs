/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

use cf_domains::accounts::ResendUserConfirmationMailerJob;
use cf_domains::{accounts, paths};
use cf_fixtures::UserBuilder;
use cf_jobs::{WorkerError, WorkerJob};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{registered_user, token_from};

fn resend(email: &str, rogue: bool) -> ResendUserConfirmationMailerJob {
    ResendUserConfirmationMailerJob {
        email: email.to_owned(),
        rogue,
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn sends_new_link_to_unconfirmed_user(pool: PgPool) {
    registered_user(&pool, "leia", "leia@example.org").await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    resend("Leia@Example.org", false)
        .execute(state.clone(), &cf_fixtures::job_model::<ResendUserConfirmationMailerJob>())
        .await
        .expect("mail should be sent");

    let sent = state.outbox.sent();
    assert_eq!(1, sent.len());
    assert_eq!("leia@example.org", sent[0].to_email);

    let confirmed = accounts::confirm_user(token_from(&sent[0].text), &pool).await.unwrap();
    assert!(confirmed.is_some_and(|user| user.is_confirmed()));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn throttles_unconfirmed_user(pool: PgPool) {
    let now = Timestamp::now().to_zoned_datetime(TimeZone::UTC).datetime();

    UserBuilder::new()
        .email("leia@example.org")
        .unconfirmed()
        .confirmation_token(accounts::hash_token("first-token"))
        .confirmation_sent_at(now)
        .create(&pool)
        .await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    resend("leia@example.org", false)
        .execute(state.clone(), &cf_fixtures::job_model::<ResendUserConfirmationMailerJob>())
        .await
        .expect("throttled job should not fail");

    assert!(state.outbox.sent().is_empty());
    assert!(accounts::confirm_user("first-token", &pool).await.unwrap().is_some());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn confirmed_user_gets_reset_link_and_stays_confirmed(pool: PgPool) {
    let user = UserBuilder::new().email("luke@example.org").create(&pool).await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    resend("luke@example.org", true)
        .execute(state.clone(), &cf_fixtures::job_model::<ResendUserConfirmationMailerJob>())
        .await
        .expect("mail should be sent");

    let sent = state.outbox.sent();
    let reset_url = paths::reset_password_url(&state.config);

    assert_eq!(1, sent.len());
    assert!(sent[0].text.contains(&reset_url), "{}", sent[0].text);
    assert!(!sent[0].text.contains("register/confirm"), "{}", sent[0].text);
    assert!(!sent[0].html.contains("register/confirm"), "{}", sent[0].html);

    let user = accounts::get_active_user(user.user_id, &pool).await.unwrap().unwrap();
    assert!(user.is_confirmed());
    assert!(user.confirmation_token.is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn throttles_confirmed_user(pool: PgPool) {
    UserBuilder::new().email("luke@example.org").create(&pool).await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    for job in [resend("luke@example.org", true), resend("luke@example.org", false)] {
        job.execute(state.clone(), &cf_fixtures::job_model::<ResendUserConfirmationMailerJob>())
            .await
            .expect("job should not fail");
    }

    assert_eq!(1, state.outbox.sent().len());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn ignores_unknown_email(pool: PgPool) {
    let state = cf_fixtures::app_state(pool).await;

    resend("nobody@example.org", true)
        .execute(state.clone(), &cf_fixtures::job_model::<ResendUserConfirmationMailerJob>())
        .await
        .expect("unknown email should not fail");

    assert!(state.outbox.sent().is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn database_errors_retry_after_rate_limit_window(pool: PgPool) {
    let state = cf_fixtures::app_state(pool.clone()).await;

    pool.close().await;
    let result = resend("leia@example.org", false)
        .execute(state.clone(), &cf_fixtures::job_model::<ResendUserConfirmationMailerJob>())
        .await;

    let Err(WorkerError::RetryIn(_, delay)) = result else {
        panic!("expected a delayed retry, got {result:?}");
    };
    assert!(delay > SignedDuration::from_mins(10), "{delay:?}");
    assert!(state.outbox.sent().is_empty());
}
