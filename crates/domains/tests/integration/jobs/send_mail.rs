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

use cf_domains::accounts::User;
use cf_domains::mail::{Mail, SendMailJob};
use cf_domains::maintenance::DatabaseMaintenanceMailerJob;
use cf_domains::messages::jobs::ModerationMailerJob;
use cf_domains::moderation_queue::{self, ReportInput};
use cf_domains::settings::Notify;
use cf_fixtures::{
    ForumBuilder, MessageBuilder, ModerationQueueEntryBuilder, OptionsBuilder, SettingsBuilder, ThreadBuilder,
    UserBuilder,
};
use cf_jobs::{WorkerError, WorkerJob};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

const MAX_LENGTH: usize = 12_288;

fn mail(to_email: &str) -> Mail {
    Mail {
        to_name: "Luke".to_owned(),
        to_email: to_email.to_owned(),
        bcc_sender: false,
        subject: "Hallo".to_owned(),
        text: "plain body".to_owned(),
        html: "<p>html body</p>".to_owned(),
    }
}

async fn queued_recipients(pool: &PgPool) -> Vec<String> {
    let payloads: Vec<serde_json::Value> =
        sqlx::query_scalar("SELECT payload FROM jobs WHERE job_name = 'SendMailJob' ORDER BY id")
            .fetch_all(pool)
            .await
            .unwrap();

    payloads
        .into_iter()
        .map(|payload| serde_json::from_value::<SendMailJob>(payload).unwrap().mail.to_email)
        .collect()
}

async fn admin(pool: &PgPool, username: &str, email: Option<&str>) -> User {
    let builder = UserBuilder::new().username(username).admin(true);

    match email {
        Some(email) => builder.email(email).create(pool).await,
        None => builder.create(pool).await,
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn invalid_addresses_fail_permanently(pool: PgPool) {
    let state = cf_fixtures::app_state(pool).await;

    let result = SendMailJob { mail: mail("kaputt") }
        .execute(state.clone(), &cf_fixtures::job_model::<SendMailJob>())
        .await;

    assert!(matches!(result, Err(WorkerError::Permanent(_))), "{result:?}");
    assert!(state.outbox.sent().is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderation_mailer_enqueues_one_mail_per_moderator(pool: PgPool) {
    let forum = ForumBuilder::new().slug("self").create(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let message = MessageBuilder::new().thread(&thread).create(&pool).await;

    for username in ["leia", "luke", "han"] {
        let user = admin(&pool, username, Some(&format!("{username}@example.org"))).await;
        let mut options = OptionsBuilder::new().build();
        options.notify_on_flagged = Some(if username == "han" { Notify::No } else { Notify::Email });

        SettingsBuilder::new()
            .user_id(user.user_id)
            .options(options)
            .create(&pool)
            .await;
    }

    let input = ReportInput {
        reason: "spam".to_owned(),
        ..ReportInput::default()
    };
    let mut conn = pool.acquire().await.unwrap();
    let entry = moderation_queue::report(&message, &input, MAX_LENGTH, &mut conn)
        .await
        .unwrap()
        .expect("entry should be created");
    drop(conn);

    let state = cf_fixtures::app_state(pool.clone()).await;

    ModerationMailerJob {
        entry_id: entry.moderation_queue_entry_id,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<ModerationMailerJob>())
    .await
    .expect("mails should be enqueued");

    assert_eq!(vec!["leia@example.org", "luke@example.org"], queued_recipients(&pool).await);
    assert!(state.outbox.sent().is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderation_mailer_handles_deleted_messages(pool: PgPool) {
    let forum = ForumBuilder::new().slug("self").create(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let message = MessageBuilder::new().thread(&thread).deleted(true).create(&pool).await;
    let user = admin(&pool, "leia", Some("leia@example.org")).await;
    let mut options = OptionsBuilder::new().build();
    options.notify_on_flagged = Some(Notify::Email);

    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(options)
        .create(&pool)
        .await;

    let entry_id = ModerationQueueEntryBuilder::new().message(&message).create(&pool).await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    ModerationMailerJob { entry_id }
        .execute(state, &cf_fixtures::job_model::<ModerationMailerJob>())
        .await
        .expect("mail should be enqueued");

    assert_eq!(vec!["leia@example.org"], queued_recipients(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn database_maintenance_mailer_enqueues_one_mail_per_admin(pool: PgPool) {
    admin(&pool, "leia", Some("leia@example.org")).await;
    admin(&pool, "luke", Some("luke@example.org")).await;
    admin(&pool, "han", None).await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    DatabaseMaintenanceMailerJob {
        error: Some("vacuum failed".to_owned()),
        invalid_indexes: Vec::new(),
    }
    .execute(state.clone(), &cf_fixtures::job_model::<DatabaseMaintenanceMailerJob>())
    .await
    .expect("mails should be enqueued");

    assert_eq!(vec!["leia@example.org", "luke@example.org"], queued_recipients(&pool).await);
    assert!(state.outbox.sent().is_empty());
}
