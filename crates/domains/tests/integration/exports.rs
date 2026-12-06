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

use std::fs::File;
use std::io::Read;

use cf_domains::exports::{self, ExportReadyMailerJob, Requested, UserExportCleanupJob, UserExportJob};
use cf_fixtures::{MediumBuilder, MessageBuilder, ThreadBuilder, UserBuilder, UserExportBuilder};
use cf_jobs::WorkerJob;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn days_ago(days: i64) -> DateTime {
    (Timestamp::now() - SignedDuration::from_hours(24 * days))
        .to_zoned_datetime(TimeZone::UTC)
        .datetime()
        .into()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn export_job_writes_archive_and_enqueues_mail(pool: PgPool) {
    let state = cf_fixtures::app_state(pool.clone()).await;
    let user = UserBuilder::new()
        .username("luke")
        .email("luke@example.org")
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new().create(&pool).await;
    MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .subject("Mein Beitrag")
        .create(&pool)
        .await;
    MediumBuilder::new()
        .filename("mine.png")
        .owner(&user)
        .create(&pool)
        .await;
    cf_domains::media::store(&state.config.media_dir, "mine.png", b"png")
        .await
        .unwrap();

    let mut conn = pool.acquire().await.unwrap();
    let requested = exports::request_export(&state.config.export_dir, user.user_id, &mut conn)
        .await
        .unwrap();
    assert_eq!(Requested::Started, requested);

    UserExportJob { user_id: user.user_id }
        .execute(state.clone(), &cf_fixtures::job_model::<UserExportJob>())
        .await
        .unwrap();

    let export = exports::get_export(user.user_id, &pool).await.unwrap().unwrap();
    let path = exports::export_path(&state.config.export_dir, export.ready_file().unwrap()).unwrap();
    let mut archive = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();

    let mut profile = String::new();
    archive
        .by_name("profile.json")
        .unwrap()
        .read_to_string(&mut profile)
        .unwrap();
    let profile: serde_json::Value = serde_json::from_str(&profile).unwrap();
    assert_eq!("luke", profile["username"]);
    assert!(profile.get("encrypted_password").is_none());

    let mut messages = String::new();
    archive
        .by_name("messages.json")
        .unwrap()
        .read_to_string(&mut messages)
        .unwrap();
    let messages: serde_json::Value = serde_json::from_str(&messages).unwrap();
    assert_eq!("Mein Beitrag", messages[0]["subject"]);

    let mut image = Vec::new();
    archive
        .by_name("media/mine.png")
        .unwrap()
        .read_to_end(&mut image)
        .unwrap();
    assert_eq!(b"png".to_vec(), image);

    let jobs: Vec<String> = sqlx::query_scalar("SELECT job_name FROM jobs WHERE job_name = 'ExportReadyMailerJob'")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(vec!["ExportReadyMailerJob".to_owned()], jobs);

    ExportReadyMailerJob { user_id: user.user_id }
        .execute(state.clone(), &cf_fixtures::job_model::<ExportReadyMailerJob>())
        .await
        .unwrap();

    let sent = state.outbox.sent();
    assert_eq!(1, sent.len());
    assert_eq!("Ihr Datenexport ist bereit", sent[0].subject);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn request_is_rejected_while_export_is_running(pool: PgPool) {
    let state = cf_fixtures::app_state(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let mut conn = pool.acquire().await.unwrap();

    exports::request_export(&state.config.export_dir, user.user_id, &mut conn)
        .await
        .unwrap();
    let again = exports::request_export(&state.config.export_dir, user.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(Requested::AlreadyRunning, again);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn cleanup_removes_expired_exports_and_files(pool: PgPool) {
    let state = cf_fixtures::app_state(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;

    std::fs::create_dir_all(&state.config.export_dir).unwrap();
    let path = state.config.export_dir.join("expired.zip");
    std::fs::write(&path, b"zip").unwrap();

    UserExportBuilder::new()
        .user(&user)
        .file_name("expired.zip")
        .finished_at(days_ago(8))
        .expires_at(days_ago(1))
        .create(&pool)
        .await;

    UserExportCleanupJob
        .execute(state.clone(), &cf_fixtures::job_model::<UserExportCleanupJob>())
        .await
        .unwrap();

    assert!(exports::get_export(user.user_id, &pool).await.unwrap().is_none());
    assert!(!path.exists());
}
