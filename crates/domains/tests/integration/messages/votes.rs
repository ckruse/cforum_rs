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
use cf_domains::messages::votes::{self, VoteType};
use cf_domains::messages::{Message, MessageRef};
use cf_domains::settings::Options;
use cf_domains::threads::Thread;
use cf_fixtures::{MessageBuilder, OptionsBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use crate::support::{locate, located};

async fn counters(message: &Message, db: &PgPool) -> (i32, i32) {
    sqlx::query_as("SELECT upvotes, downvotes FROM messages WHERE message_id = $1")
        .bind(message.message_id)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn score(user_id: i64, db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COALESCE(SUM(value), 0) FROM scores WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn accepted(message: &Message, db: &PgPool) -> Option<String> {
    sqlx::query_scalar("SELECT flags->>'accepted' FROM messages WHERE message_id = $1")
        .bind(message.message_id)
        .fetch_one(db)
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

async fn score_badge_jobs(db: &PgPool) -> Vec<serde_json::Value> {
    sqlx::query_scalar("SELECT payload FROM jobs WHERE job_name = 'ScoreBadgeDistributorJob' ORDER BY id")
        .fetch_all(db)
        .await
        .unwrap()
}

async fn with_messages(mut thread: Thread, db: &PgPool) -> Thread {
    thread.messages = sqlx::query_as("SELECT * FROM messages WHERE thread_id = $1 ORDER BY message_id")
        .bind(thread.thread_id)
        .fetch_all(db)
        .await
        .unwrap();

    thread
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn upvoting_twice_keeps_the_vote_until_withdrawn(db: PgPool) {
    let author = UserBuilder::new().create(&db).await;
    let voter = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().user_id(author.user_id).create(&db).await;
    let target = located(&message, &db).await;
    let settings = Options::default();
    let mut conn = db.acquire().await.unwrap();

    let effects = votes::vote(target.target(), voter.user_id, VoteType::Up, &settings, &mut conn)
        .await
        .unwrap();
    assert_eq!(
        effects,
        Effects::new()
            .message_scored(&target.forum, &target.thread, message.message_id, 1, 0)
            .user_changed(voter.user_id)
            .counts_changed(voter.user_id)
            .user_changed(author.user_id)
            .counts_changed(author.user_id)
    );

    assert_eq!((1, 0), counters(&message, &db).await);
    assert_eq!(10, score(author.user_id, &db).await);

    let _ = votes::vote(target.target(), voter.user_id, VoteType::Up, &settings, &mut conn)
        .await
        .unwrap();
    assert_eq!((1, 0), counters(&message, &db).await);
    assert_eq!(10, score(author.user_id, &db).await);

    let _ = votes::withdraw(target.target(), voter.user_id, VoteType::Down, &mut conn)
        .await
        .unwrap();
    assert_eq!((1, 0), counters(&message, &db).await);

    let _ = votes::withdraw(target.target(), voter.user_id, VoteType::Up, &mut conn)
        .await
        .unwrap();
    assert_eq!((0, 0), counters(&message, &db).await);
    assert_eq!(0, score(author.user_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn switching_to_a_downvote_replaces_the_upvote_and_charges_the_voter(db: PgPool) {
    let author = UserBuilder::new().create(&db).await;
    let voter = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().user_id(author.user_id).create(&db).await;
    let target = located(&message, &db).await;
    let settings = Options::default();
    let mut conn = db.acquire().await.unwrap();

    let _ = votes::vote(target.target(), voter.user_id, VoteType::Up, &settings, &mut conn)
        .await
        .unwrap();
    let _ = votes::vote(target.target(), voter.user_id, VoteType::Down, &settings, &mut conn)
        .await
        .unwrap();

    assert_eq!((0, 1), counters(&message, &db).await);
    assert_eq!(-1, score(author.user_id, &db).await);
    assert_eq!(-1, score(voter.user_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn accepting_scores_the_author_and_unaccepting_takes_it_back(db: PgPool) {
    let starter = UserBuilder::new().create(&db).await;
    let author = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new()
        .message(MessageBuilder::new().user_id(starter.user_id))
        .create(&db)
        .await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .user_id(author.user_id)
        .create(&db)
        .await;
    let thread = with_messages(thread, &db).await;
    let (forum, _) = locate(&answer, &db).await;
    let target = MessageRef {
        forum: &forum,
        thread: &thread,
        message: &answer,
    };

    let settings = Options::default();
    let mut conn = db.acquire().await.unwrap();

    let scored = Effects::new()
        .message_scored(&forum, &thread, answer.message_id, 0, 0)
        .user_changed(starter.user_id)
        .counts_changed(starter.user_id)
        .user_changed(author.user_id)
        .counts_changed(author.user_id)
        .thread_changed(&forum, &thread, &[]);

    let effects = votes::accept(target, starter.user_id, &settings, &mut conn)
        .await
        .unwrap();
    assert_eq!(effects, scored);
    assert_eq!(Some("yes".to_owned()), accepted(&answer, &db).await);
    assert_eq!(15, score(author.user_id, &db).await);
    assert_eq!(1, audits(answer.message_id, "accepted-score", &db).await);
    assert_eq!(vec![serde_json::json!({ "user_id": author.user_id })], score_badge_jobs(&db).await);

    let effects = votes::unaccept(target, starter.user_id, &mut conn).await.unwrap();
    assert_eq!(effects, scored);
    assert_eq!(None, accepted(&answer, &db).await);
    assert_eq!(0, score(author.user_id, &db).await);
    assert_eq!(1, audits(answer.message_id, "accepted-no-unscore", &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn accepting_an_own_answer_uses_the_self_value(db: PgPool) {
    let starter = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new()
        .message(MessageBuilder::new().user_id(starter.user_id))
        .create(&db)
        .await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .user_id(starter.user_id)
        .create(&db)
        .await;
    let thread = with_messages(thread, &db).await;
    let (forum, _) = locate(&answer, &db).await;
    let target = MessageRef {
        forum: &forum,
        thread: &thread,
        message: &answer,
    };

    let settings = OptionsBuilder::new().accept_self_value(Some(5)).build();
    let mut conn = db.acquire().await.unwrap();

    let _ = votes::accept(target, starter.user_id, &settings, &mut conn)
        .await
        .unwrap();

    assert_eq!(5, score(starter.user_id, &db).await);
}

async fn wait_for_lock_waiters(count: i64, db: &PgPool) {
    for _ in 0..200 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(db)
        .await
        .unwrap();

        if waiting >= count {
            return;
        }

        tokio::task::yield_now().await;
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    panic!("expected {count} transactions waiting for locks");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn concurrent_first_votes_do_not_collide(db: PgPool) {
    let author = UserBuilder::new().create(&db).await;
    let voter = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().user_id(author.user_id).create(&db).await;
    let target = located(&message, &db).await;
    let settings = Options::default();

    let mut blocker = db.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM messages WHERE message_id = $1 FOR UPDATE")
        .bind(message.message_id)
        .execute(&mut *blocker)
        .await
        .unwrap();

    let mut first = db.acquire().await.unwrap();
    let mut second = db.acquire().await.unwrap();

    let (first, second, ()) = tokio::join!(
        votes::vote(target.target(), voter.user_id, VoteType::Up, &settings, &mut first),
        votes::vote(target.target(), voter.user_id, VoteType::Up, &settings, &mut second),
        async {
            wait_for_lock_waiters(2, &db).await;
            blocker.commit().await.unwrap();
        }
    );

    let _ = first.unwrap();
    let _ = second.unwrap();

    assert_eq!((1, 0), counters(&message, &db).await);
}
