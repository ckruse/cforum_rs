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
use cf_domains::threads::Thread;
use cf_domains::visibility::{Deleted, Visibility};
use cf_fixtures::{MessageBuilder, ThreadBuilder, UserBuilder};
use cf_query_builder as sql;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn visible_message_ids(thread: &Thread, vis: &Visibility, db: &PgPool) -> Vec<i64> {
    let query = sql::select()
        .select("m.message_id")
        .from("messages m")
        .and_where_with_args("m.thread_id = $n", vec![thread.thread_id])
        .unwrap();

    vis.restrict_messages(query, "m")
        .unwrap()
        .order_by("m.message_id")
        .into_query_scalar()
        .fetch_all(db)
        .await
        .unwrap()
}

fn deleted_with_reason() -> MessageBuilder {
    MessageBuilder::new().deleted(true).flags(Flags {
        reason: Some("spam".to_owned()),
        mentions: vec![],
        no_answer_admin: None,
        no_answer: false,
        accepted: false,
        flagged: None,
        flagged_dup_url: None,
        custom_reason: None,
    })
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn hides_deleted_messages_by_default(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;
    deleted_with_reason().thread(&thread).create(&db).await;

    let ids = visible_message_ids(&thread, &Visibility::new(), &db).await;

    assert_eq!(vec![thread.message_id], ids);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn shows_deleted_messages_with_reason_when_requested(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let other_thread = ThreadBuilder::new().create(&db).await;
    MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;
    let with_reason = deleted_with_reason().thread(&thread).create(&db).await;
    deleted_with_reason().thread(&other_thread).create(&db).await;

    let vis = Visibility {
        deleted: Deleted::ShowWithReason,
        forum_ids: vec![],
        user_id: None,
        view_all_forum_ids: vec![],
    };
    let ids = visible_message_ids(&thread, &vis, &db).await;

    assert_eq!(vec![thread.message_id, with_reason.message_id], ids);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn shows_only_own_drafts(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let own_draft = MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .draft(true)
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&thread)
        .user_id(other.user_id)
        .draft(true)
        .create(&db)
        .await;

    let vis = Visibility {
        user_id: Some(user.user_id),
        forum_ids: vec![],
        view_all_forum_ids: vec![],
        deleted: Deleted::Hide,
    };
    assert_eq!(vec![thread.message_id, own_draft.message_id], visible_message_ids(&thread, &vis, &db).await);

    assert_eq!(vec![thread.message_id], visible_message_ids(&thread, &Visibility::new(), &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn view_all_shows_everything(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let deleted = MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;
    let draft = MessageBuilder::new().thread(&thread).draft(true).create(&db).await;

    let vis = Visibility {
        view_all_forum_ids: vec![thread.forum_id],
        forum_ids: vec![],
        user_id: None,
        deleted: Deleted::Hide,
    };
    let ids = visible_message_ids(&thread, &vis, &db).await;

    assert_eq!(vec![thread.message_id, deleted.message_id, draft.message_id], ids);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn view_all_is_limited_to_listed_forums(db: PgPool) {
    let moderated = ThreadBuilder::new().create(&db).await;
    let other = ThreadBuilder::new().create(&db).await;
    let deleted = MessageBuilder::new().thread(&moderated).deleted(true).create(&db).await;
    let draft = MessageBuilder::new().thread(&moderated).draft(true).create(&db).await;
    MessageBuilder::new().thread(&other).deleted(true).create(&db).await;
    MessageBuilder::new().thread(&other).draft(true).create(&db).await;

    let vis = Visibility {
        view_all_forum_ids: vec![moderated.forum_id],
        forum_ids: vec![],
        user_id: None,
        deleted: Deleted::Hide,
    };

    assert_eq!(
        vec![moderated.message_id, deleted.message_id, draft.message_id],
        visible_message_ids(&moderated, &vis, &db).await
    );
    assert_eq!(vec![other.message_id], visible_message_ids(&other, &vis, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn view_all_keeps_own_drafts_and_reasons_in_other_forums(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let moderated = ThreadBuilder::new().create(&db).await;
    let other = ThreadBuilder::new().create(&db).await;
    let own_draft = MessageBuilder::new()
        .thread(&other)
        .user_id(user.user_id)
        .draft(true)
        .create(&db)
        .await;
    let with_reason = deleted_with_reason().thread(&other).create(&db).await;
    MessageBuilder::new().thread(&other).deleted(true).create(&db).await;

    let vis = Visibility {
        view_all_forum_ids: vec![moderated.forum_id],
        forum_ids: vec![],
        user_id: Some(user.user_id),
        deleted: Deleted::ShowWithReason,
    };

    assert_eq!(
        vec![other.message_id, own_draft.message_id, with_reason.message_id],
        visible_message_ids(&other, &vis, &db).await
    );
}
