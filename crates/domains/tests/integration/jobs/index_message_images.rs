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

use cf_domains::messages::jobs::IndexMessageImagesJob;
use cf_fixtures::{ForumBuilder, MediumBuilder, MessageBuilder, MessageMediumBuilder, ThreadBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn replaces_references_with_embedded_images(pool: PgPool) {
    let forum = ForumBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let first = MediumBuilder::new().filename("a.png").create(&pool).await.medium_id;
    let second = MediumBuilder::new().filename("b.svg").create(&pool).await.medium_id;
    let stale = MediumBuilder::new().filename("stale.png").create(&pool).await.medium_id;

    let content = "[![A](/images/a.png?size=medium)](/images/a.png)\n\n![B](/images/b.svg)\n\n![X](/images/unknown.png) ![E](https://example.org/a.png)";
    let message = MessageBuilder::new()
        .thread(&thread)
        .content(content)
        .create(&pool)
        .await;

    MessageMediumBuilder::new()
        .message(&message)
        .medium_id(stale)
        .create(&pool)
        .await;

    let state = cf_fixtures::app_state(pool.clone()).await;

    IndexMessageImagesJob {
        message_id: message.message_id,
    }
    .execute(state, &cf_fixtures::job_model::<IndexMessageImagesJob>())
    .await
    .unwrap();

    let media: Vec<i64> =
        sqlx::query_scalar("SELECT medium_id FROM messages_media WHERE message_id = $1 ORDER BY medium_id")
            .bind(message.message_id)
            .fetch_all(&pool)
            .await
            .unwrap();

    assert_eq!(vec![first, second], media);
}
