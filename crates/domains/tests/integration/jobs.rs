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

use cf_domains::accounts::{self, ResetPasswordMailerJob, User};
use cf_domains::paths;
use cf_fixtures::UserBuilder;
use cf_jobs::{WorkerError, WorkerJob};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

mod inactivity_notification;
mod index_message_images;
mod notify_mentions;
mod notify_new_cite;
mod notify_new_message;
mod notify_new_thread;
mod notify_thread_moved;
mod resend_user_confirmation_mailer;
mod send_mail;
mod user_confirmation_mailer;

async fn registered_user(pool: &PgPool, username: &str, email: &str) -> User {
    let data = accounts::RegistrationData {
        username: username.to_owned(),
        email: email.to_owned(),
        password: "a very secret password".to_owned(),
        password_confirmation: "a very secret password".to_owned(),
    };

    let mut conn = pool.acquire().await.unwrap();

    match accounts::create_user(&data, &[], &mut conn).await.unwrap() {
        accounts::Create::Created(user) => *user,
        accounts::Create::EmailTaken => panic!("email {email} already taken"),
    }
}

fn token_from(text: &str) -> &str {
    text.split("token=")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap_or_else(|| panic!("no token in mail: {text}"))
}

fn mailer(user_id: i64) -> ResetPasswordMailerJob {
    ResetPasswordMailerJob { user_id }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn sends_reset_mail_with_link(pool: PgPool) {
    let user = UserBuilder::new()
        .username("luke")
        .email("luke@example.org")
        .create(&pool)
        .await;
    let state = cf_fixtures::app_state(pool).await;

    mailer(user.user_id)
        .execute(state.clone(), &cf_fixtures::job_model::<ResetPasswordMailerJob>())
        .await
        .expect("mail should be sent");

    let sent = state.outbox.sent();
    assert_eq!(1, sent.len());

    let token = token_from(&sent[0].text);
    let url = paths::password_reset_mail_url(&state.config, token);

    let found = accounts::get_user_by_reset_password_token(token, &state.pool)
        .await
        .unwrap()
        .map(|found| found.user_id);
    assert_eq!(Some(user.user_id), found);

    assert_eq!("luke@example.org", sent[0].to_email);
    assert_eq!("luke", sent[0].to_name);
    assert_eq!("Ihr Link um das Passwort zurückzusetzen", sent[0].subject);
    assert!(sent[0].text.contains(&url), "{}", sent[0].text);
    assert!(sent[0].html.contains(&url), "{}", sent[0].html);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn classifies_errors(pool: PgPool) {
    let without_email = UserBuilder::new().create(&pool).await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    let permanent = [("unknown user", -1), ("no email", without_email.user_id)];

    for (case, user_id) in permanent {
        let result = mailer(user_id)
            .execute(state.clone(), &cf_fixtures::job_model::<ResetPasswordMailerJob>())
            .await;
        assert!(matches!(result, Err(WorkerError::Permanent(_))), "{case}: {result:?}");
    }

    pool.close().await;
    let result = mailer(without_email.user_id)
        .execute(state.clone(), &cf_fixtures::job_model::<ResetPasswordMailerJob>())
        .await;
    assert!(matches!(result, Err(WorkerError::Retry(_))), "closed pool: {result:?}");

    assert!(state.outbox.sent().is_empty());
}
