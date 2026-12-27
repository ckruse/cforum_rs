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

use cf_domains::forums::Forum;
use cf_domains::groups::AccessLevel;
use cf_domains::paths;
use cf_domains::reviews::notify_users;
use cf_domains::reviews::store::{self, user_review};
use cf_domains::visibility::Visibility;
use cf_fixtures::{ForumBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use jiff::civil::date;
use pretty_assertions::assert_eq;
use sqlx::PgPool;
use url::Url;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn user_review_splits_years_in_berlin_time(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;

    for created_at in [date(2025, 12, 31).at(22, 30, 0, 0), date(2025, 12, 31).at(23, 30, 0, 0)] {
        MessageBuilder::new()
            .thread(&thread)
            .user_id(user.user_id)
            .created_at(created_at)
            .create(&db)
            .await;
    }

    let vis = Visibility {
        forum_ids: vec![thread.forum_id],
        ..Visibility::new()
    };
    let base = Url::parse("https://forum.example.org/").unwrap();
    let mut conn = db.acquire().await.unwrap();

    let old = user_review(user.user_id, 2025, &vis, true, &base, &mut conn)
        .await
        .unwrap()
        .unwrap();
    let new = user_review(user.user_id, 2026, &vis, true, &base, &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert_eq!((1, 1), (old.messages, new.messages));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_review_is_stored_and_refreshed_after_changes(db: PgPool) {
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&db)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let message = MessageBuilder::new()
        .thread(&thread)
        .created_at(date(2017, 6, 1).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let state = cf_fixtures::app_state(db.clone()).await;

    let review = store::forum_review(&state, 2017).await.unwrap().unwrap();
    assert!(review.best.is_empty());

    sqlx::query!("UPDATE messages SET upvotes = 3 WHERE message_id = $1", message.message_id)
        .execute(&db)
        .await
        .unwrap();

    let stale = sqlx::query_scalar!("SELECT stale FROM forum_reviews WHERE year = 2017")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(stale);

    store::refresh_stale(&state).await.unwrap();

    let review = store::forum_review(&state, 2017).await.unwrap().unwrap();
    let best = review
        .best
        .iter()
        .map(|entry| entry.message.message_id)
        .collect::<Vec<_>>();
    let stale = sqlx::query_scalar!("SELECT stale FROM forum_reviews WHERE year = 2017")
        .fetch_one(&db)
        .await
        .unwrap();

    assert_eq!((vec![message.message_id], false), (best, stale));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn user_review_is_stored_per_scope(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;

    MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .created_at(date(2017, 6, 1).at(12, 0, 0, 0))
        .create(&db)
        .await;

    let vis = Visibility {
        forum_ids: vec![thread.forum_id],
        ..Visibility::new()
    };
    let base = Url::parse("https://forum.example.org/").unwrap();
    let mut conn = db.acquire().await.unwrap();

    let own = user_review(user.user_id, 2017, &vis, true, &base, &mut conn)
        .await
        .unwrap()
        .unwrap();
    let foreign = user_review(user.user_id, 2017, &vis, false, &base, &mut conn)
        .await
        .unwrap()
        .unwrap();
    let rows = sqlx::query_scalar!(r#"SELECT COUNT(*) AS "count!" FROM user_reviews WHERE user_id = $1"#, user.user_id)
        .fetch_one(&db)
        .await
        .unwrap();

    assert_eq!((true, false, 2), (own.hours.is_some(), foreign.hours.is_some(), rows));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn refresh_stale_creates_missing_forum_reviews(db: PgPool) {
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&db)
        .await;
    sqlx::query!("UPDATE forums SET created_at = '2024-01-01' WHERE forum_id = $1", forum.forum_id)
        .execute(&db)
        .await
        .unwrap();
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    MessageBuilder::new()
        .thread(&thread)
        .created_at(date(2024, 6, 1).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let state = cf_fixtures::app_state(db.clone()).await;

    store::refresh_stale(&state).await.unwrap();

    let years = sqlx::query_scalar!("SELECT year FROM forum_reviews")
        .fetch_all(&db)
        .await
        .unwrap();

    assert!(years.contains(&2024));
}

async fn create_messages(user_id: i64, forum: &Forum, count: usize, db: &PgPool) {
    let thread = ThreadBuilder::new().forum(forum).create(db).await;

    for _ in 0..count {
        MessageBuilder::new()
            .thread(&thread)
            .user_id(user_id)
            .created_at(date(2017, 6, 1).at(12, 0, 0, 0))
            .create(db)
            .await;
    }
}

async fn review_notifications(db: &PgPool) -> Vec<(i64, String, String)> {
    sqlx::query_as("SELECT recipient_id, subject, path FROM notifications WHERE otype = 'review:year' AND oid = 2017")
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn active_authors_are_notified_once_about_their_review(db: PgPool) {
    let forum = ForumBuilder::new().user_access(AccessLevel::Read).create(&db).await;
    let active = UserBuilder::new().create(&db).await;
    let occasional = UserBuilder::new().create(&db).await;
    create_messages(active.user_id, &forum, 5, &db).await;
    create_messages(occasional.user_id, &forum, 4, &db).await;
    let state = cf_fixtures::app_state(db.clone()).await;

    notify_users(&state, 2017).await.unwrap();
    notify_users(&state, 2017).await.unwrap();

    assert_eq!(
        vec![(
            active.user_id,
            "Ihr Forumsjahr 2017 ist da: 5 Beiträge".to_owned(),
            paths::user_review_url(&state.config, active.user_id, 2017),
        )],
        review_notifications(&db).await
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn messages_in_inaccessible_forums_do_not_trigger_a_review_notification(db: PgPool) {
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::None)
        .user_access(AccessLevel::None)
        .create(&db)
        .await;
    let user = UserBuilder::new().create(&db).await;
    create_messages(user.user_id, &forum, 5, &db).await;
    let state = cf_fixtures::app_state(db.clone()).await;

    notify_users(&state, 2017).await.unwrap();

    assert!(review_notifications(&db).await.is_empty());
}
