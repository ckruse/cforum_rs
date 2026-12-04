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

use cf_domains::messages::Flags;
use cf_domains::profiles;
use cf_domains::visibility::{Deleted, Visibility};
use cf_fixtures::{MessageBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn count_messages_follows_deleted_visibility(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .deleted(true)
        .flags(Flags {
            reason: Some("spam".to_owned()),
            mentions: vec![],
            no_answer_admin: None,
            no_answer: false,
            accepted: false,
        })
        .create(&db)
        .await;

    let vis = Visibility {
        forum_ids: vec![thread.forum_id],
        deleted: Deleted::ShowWithReason,
        ..Visibility::new()
    };
    let mut conn = db.acquire().await.unwrap();
    let page = profiles::list_messages(user.user_id, &vis, 1, 10, &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(2, page.total);
    assert_eq!(2, page.messages.len());
}
