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
use cf_domains::cites::{CiteNotificationMailerJob, NotifyNewCiteJob};
use cf_domains::settings::Notify;
use cf_fixtures::{CiteBuilder, OptionsBuilder, SettingsBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn user(pool: &PgPool, username: &str, notify: Notify) -> User {
    let user = UserBuilder::new()
        .username(username)
        .email(format!("{username}@example.org"))
        .create(pool)
        .await;

    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(OptionsBuilder::new().notify_on_cite(Some(notify)).build())
        .create(pool)
        .await;

    user
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn notifies_watchers_except_creator_and_mails_on_request(pool: PgPool) {
    let creator = user(&pool, "creator", Notify::Yes).await;
    let watcher = user(&pool, "watcher", Notify::Yes).await;
    let mailed = user(&pool, "mailed", Notify::Email).await;
    user(&pool, "ignorant", Notify::No).await;
    let leaving = UserBuilder::new().in_deletion(true).create(&pool).await;
    SettingsBuilder::new()
        .user_id(leaving.user_id)
        .options(OptionsBuilder::new().notify_on_cite(Some(Notify::Yes)).build())
        .create(&pool)
        .await;

    let cite = CiteBuilder::new().creator(&creator).create(&pool).await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    NotifyNewCiteJob { cite_id: cite.cite_id }
        .execute(state.clone(), &cf_fixtures::job_model::<NotifyNewCiteJob>())
        .await
        .expect("notifications should be created");

    let notified: Vec<i64> =
        sqlx::query_scalar("SELECT recipient_id FROM notifications WHERE otype = 'cite:create' ORDER BY recipient_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let mut expected = vec![watcher.user_id, mailed.user_id];
    expected.sort();

    assert_eq!(expected, notified);

    let payload: serde_json::Value =
        sqlx::query_scalar("SELECT payload FROM jobs WHERE job_name = 'CiteNotificationMailerJob'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let job: CiteNotificationMailerJob = serde_json::from_value(payload).unwrap();

    assert_eq!(mailed.user_id, job.user_id);

    job.execute(state.clone(), &cf_fixtures::job_model::<CiteNotificationMailerJob>())
        .await
        .expect("mail should be sent");

    let sent = state.outbox.sent();
    let url = cf_domains::paths::cite_url(&state.config, cite.cite_id);

    assert_eq!(1, sent.len());
    assert_eq!("mailed@example.org", sent[0].to_email);
    assert!(sent[0].text.contains(&url), "{}", sent[0].text);
    assert!(sent[0].html.contains(&url), "{}", sent[0].html);
}
