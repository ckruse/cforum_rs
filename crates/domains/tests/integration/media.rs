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

use cf_domains::media::CleanImagesJob;
use cf_domains::messages;
use cf_fixtures::{AdventDayBuilder, MediumBuilder, MessageBuilder, PrivMessageBuilder, ThreadBuilder};
use cf_jobs::WorkerJob;
use jiff::civil::date;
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

async fn remaining(db: &PgPool) -> Vec<String> {
    let mut filenames: Vec<String> = sqlx::query_scalar("SELECT filename FROM media")
        .fetch_all(db)
        .await
        .unwrap();

    filenames.sort();
    filenames
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn clean_images_deletes_old_unreferenced_images_and_their_files(pool: PgPool) {
    let state = cf_fixtures::app_state(pool.clone()).await;
    MediumBuilder::new()
        .filename("orphan.png")
        .created_at(days_ago(15))
        .create(&pool)
        .await;
    cf_domains::media::store(&state.config.media_dir, "orphan.png", b"png")
        .await
        .unwrap();

    CleanImagesJob
        .execute(state.clone(), &cf_fixtures::job_model::<CleanImagesJob>())
        .await
        .unwrap();

    assert_eq!(Vec::<String>::new(), remaining(&pool).await);
    assert!(!state.config.media_dir.join("orphan.png").exists());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn clean_images_keeps_referenced_and_recent_images(pool: PgPool) {
    let thread = ThreadBuilder::new().create(&pool).await;
    MessageBuilder::new()
        .thread(&thread)
        .content("![Bild](/images/in-content.png)")
        .create(&pool)
        .await;
    PrivMessageBuilder::new()
        .body("![Bild](/images/in-pm.png)")
        .create(&pool)
        .await;
    AdventDayBuilder::new()
        .date(date(2026, 12, 24))
        .content("![Bild](/images/in-advent.png)")
        .create(&pool)
        .await;

    MediumBuilder::new()
        .filename("in-pm.png")
        .created_at(days_ago(15))
        .create(&pool)
        .await;
    MediumBuilder::new()
        .filename("in-advent.png")
        .created_at(days_ago(15))
        .create(&pool)
        .await;
    MediumBuilder::new()
        .filename("indexed.png")
        .created_at(days_ago(15))
        .create(&pool)
        .await;
    MediumBuilder::new()
        .filename("in-content.png")
        .created_at(days_ago(15))
        .create(&pool)
        .await;
    MediumBuilder::new()
        .filename("recent.png")
        .created_at(days_ago(13))
        .create(&pool)
        .await;
    MediumBuilder::new()
        .filename("in_content.png")
        .created_at(days_ago(15))
        .create(&pool)
        .await;
    messages::add_image_references(thread.message_id, &["indexed.png".to_owned()], &pool)
        .await
        .unwrap();

    CleanImagesJob
        .execute(cf_fixtures::app_state(pool.clone()).await, &cf_fixtures::job_model::<CleanImagesJob>())
        .await
        .unwrap();

    assert_eq!(
        vec![
            "in-advent.png",
            "in-content.png",
            "in-pm.png",
            "indexed.png",
            "recent.png"
        ],
        remaining(&pool).await
    );
}
