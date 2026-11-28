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

use cf_domains::effects::Effects;
use cf_domains::messages::no_answer;
use cf_fixtures::{MessageBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use crate::support::located;

async fn states(message_ids: &[i64], db: &PgPool) -> Vec<(i64, Option<String>, Option<String>)> {
    sqlx::query_as(
        "SELECT message_id, flags->>'no-answer-admin', flags->>'reason' FROM messages WHERE message_id = ANY($1) \
         ORDER BY message_id",
    )
    .bind(message_ids)
    .fetch_all(db)
    .await
    .unwrap()
}

async fn audits(message_id: i64, act: &str, db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM auditing WHERE relation = 'messages' AND relid = $1 AND act = $2")
        .bind(message_id)
        .bind(act)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forbid_flags_subtree_and_keeps_reason_on_root_only(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let root = MessageBuilder::new().thread(&thread).create(&db).await;
    let closed = MessageBuilder::new().thread(&thread).parent(&root).create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).parent(&closed).create(&db).await;

    let target = located(&closed, &db).await;
    let mut conn = db.acquire().await.unwrap();
    let effects = no_answer::forbid(target.target(), Some("off-topic"), false, moderator.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(effects, Effects::new().thread_changed(&target.forum, &target.thread, &[]));

    let yes = Some("yes".to_owned());
    assert_eq!(
        states(&[root.message_id, closed.message_id, answer.message_id], &db).await,
        vec![
            (root.message_id, None, None),
            (closed.message_id, yes.clone(), Some("off-topic".to_owned())),
            (answer.message_id, yes, None),
        ]
    );
    assert_eq!(audits(closed.message_id, "flag-no-answer", &db).await, 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn allow_unflags_subtree_and_drops_reason(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let root = MessageBuilder::new().thread(&thread).create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).parent(&root).create(&db).await;

    let target = located(&root, &db).await;
    let mut conn = db.acquire().await.unwrap();
    let _ = no_answer::forbid(target.target(), Some("spam"), false, moderator.user_id, &mut conn)
        .await
        .unwrap();
    let effects = no_answer::allow(target.target(), moderator.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(effects, Effects::new().thread_changed(&target.forum, &target.thread, &[]));

    assert_eq!(
        states(&[root.message_id, answer.message_id], &db).await,
        vec![(root.message_id, None, None), (answer.message_id, None, None)]
    );
    assert_eq!(audits(root.message_id, "unflag-no-answer", &db).await, 1);
}
