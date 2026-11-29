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

use cf_domains::badges::{
    NewMessageBadgeDistributorJob, ScoreBadgeDistributorJob, VoteBadgeDistributorJob, YearlingBadgeDistributorJob,
};
use cf_domains::messages::Message;
use cf_domains::messages::votes::{self, VoteType};
use cf_domains::settings::Options;
use cf_fixtures::{BadgeBuilder, BadgeUserBuilder, MessageBuilder, ScoreBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use crate::support::located;

async fn badges_of(user_id: i64, db: &PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT b.slug FROM badges_users bu JOIN badges b USING (badge_id) WHERE bu.user_id = $1 ORDER BY b.slug",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .unwrap()
}

async fn badge_notifications(user_id: i64, db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE recipient_id = $1 AND otype = 'badge'")
        .bind(user_id)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn badge_audits(db: &PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT contents->>'slug' FROM auditing WHERE relation = 'badges_users' AND act = 'badge-gained' ORDER BY 1",
    )
    .fetch_all(db)
    .await
    .unwrap()
}

async fn upvote(message: &Message, user_id: i64, db: &PgPool) -> i64 {
    let target = located(message, db).await;
    let mut conn = db.acquire().await.unwrap();
    let _ = votes::vote(target.target(), user_id, VoteType::Up, &Options::default(), &mut conn)
        .await
        .unwrap();

    sqlx::query_scalar("SELECT vote_id FROM votes WHERE user_id = $1 AND message_id = $2")
        .bind(user_id)
        .bind(message.message_id)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn distribute(vote_id: i64, db: &PgPool) {
    VoteBadgeDistributorJob { vote_id }
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<VoteBadgeDistributorJob>())
        .await
        .unwrap();
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn first_upvote_rewards_voter_and_author_once(db: PgPool) {
    BadgeBuilder::new().slug("enthusiast").create(&db).await;
    BadgeBuilder::new().slug("donee").create(&db).await;
    let author = UserBuilder::new().create(&db).await;
    let voter = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().user_id(author.user_id).create(&db).await;

    let vote_id = upvote(&message, voter.user_id, &db).await;
    distribute(vote_id, &db).await;
    distribute(vote_id, &db).await;

    assert_eq!(vec!["enthusiast".to_owned()], badges_of(voter.user_id, &db).await);
    assert_eq!(vec!["donee".to_owned()], badges_of(author.user_id, &db).await);
    assert_eq!(1, badge_notifications(voter.user_id, &db).await);
    assert_eq!(1, badge_notifications(author.user_id, &db).await);
    assert_eq!(vec!["donee".to_owned(), "enthusiast".to_owned()], badge_audits(&db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn score_badges_follow_the_authors_score(db: PgPool) {
    BadgeBuilder::new()
        .slug("ten-points")
        .score_needed(Some(10))
        .create(&db)
        .await;
    BadgeBuilder::new()
        .slug("eleven-points")
        .score_needed(Some(11))
        .create(&db)
        .await;
    let author = UserBuilder::new().create(&db).await;
    let voter = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().user_id(author.user_id).create(&db).await;

    let vote_id = upvote(&message, voter.user_id, &db).await;
    distribute(vote_id, &db).await;

    assert_eq!(vec!["ten-points".to_owned()], badges_of(author.user_id, &db).await);
}

async fn distribute_by_score(user_id: i64, db: &PgPool) {
    ScoreBadgeDistributorJob { user_id }
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<ScoreBadgeDistributorJob>())
        .await
        .unwrap();
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn score_job_grants_reached_score_badges(db: PgPool) {
    BadgeBuilder::new()
        .slug("fifteen-points")
        .score_needed(Some(15))
        .create(&db)
        .await;
    let author = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().user_id(author.user_id).create(&db).await;
    ScoreBuilder::new()
        .user(&author)
        .message(&message)
        .value(15)
        .create(&db)
        .await;

    distribute_by_score(author.user_id, &db).await;

    assert_eq!(vec!["fifteen-points".to_owned()], badges_of(author.user_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn withdrawn_votes_grant_nothing(db: PgPool) {
    BadgeBuilder::new().slug("enthusiast").create(&db).await;
    let voter = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().create(&db).await;

    let vote_id = upvote(&message, voter.user_id, &db).await;
    let target = located(&message, &db).await;
    let mut conn = db.acquire().await.unwrap();
    let _ = votes::vote(target.target(), voter.user_id, VoteType::Up, &Options::default(), &mut conn)
        .await
        .unwrap();
    distribute(vote_id, &db).await;

    assert!(badges_of(voter.user_id, &db).await.is_empty());
}

async fn distribute_for_message(message_id: i64, db: &PgPool) {
    NewMessageBadgeDistributorJob { message_id }
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<NewMessageBadgeDistributorJob>())
        .await
        .unwrap();
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn hundredth_message_earns_chisel_once(db: PgPool) {
    BadgeBuilder::new().slug("chisel").create(&db).await;
    let author = UserBuilder::new().create(&db).await;

    for _ in 0..99 {
        MessageBuilder::new().user_id(author.user_id).create(&db).await;
    }

    let message = MessageBuilder::new().user_id(author.user_id).create(&db).await;
    distribute_for_message(message.message_id, &db).await;
    distribute_for_message(message.message_id, &db).await;

    assert_eq!(vec!["chisel".to_owned()], badges_of(author.user_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn answering_an_upvoted_foreign_message_earns_teacher(db: PgPool) {
    BadgeBuilder::new().slug("teacher").create(&db).await;
    let asker = UserBuilder::new().create(&db).await;
    let author = UserBuilder::new().create(&db).await;
    let parent = MessageBuilder::new()
        .user_id(asker.user_id)
        .upvotes(1)
        .create(&db)
        .await;
    let answer = MessageBuilder::new()
        .parent(&parent)
        .user_id(author.user_id)
        .create(&db)
        .await;

    distribute_for_message(answer.message_id, &db).await;

    assert_eq!(vec!["teacher".to_owned()], badges_of(author.user_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deactivated_teacher_badge_is_not_granted_again(db: PgPool) {
    let teacher = BadgeBuilder::new().slug("teacher").create(&db).await;
    let asker = UserBuilder::new().create(&db).await;
    let author = UserBuilder::new().create(&db).await;
    BadgeUserBuilder::new()
        .user(&author)
        .badge(&teacher)
        .active(false)
        .create(&db)
        .await;
    let parent = MessageBuilder::new()
        .user_id(asker.user_id)
        .upvotes(1)
        .create(&db)
        .await;
    let answer = MessageBuilder::new()
        .parent(&parent)
        .user_id(author.user_id)
        .create(&db)
        .await;

    distribute_for_message(answer.message_id, &db).await;

    assert_eq!(vec!["teacher".to_owned()], badges_of(author.user_id, &db).await);
}

async fn distribute_yearlings(db: &PgPool) {
    YearlingBadgeDistributorJob
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<YearlingBadgeDistributorJob>())
        .await
        .unwrap();
}

fn registered_two_years_ago() -> DateTime {
    Timestamp::now().to_zoned_datetime(TimeZone::UTC).datetime() - 2.years() - 1.day()
}

fn in_year_after(registered: DateTime) -> DateTime {
    jiff::civil::date(registered.year() + 1, 6, 1).at(12, 0, 0, 0)
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn active_user_earns_yearling_once(db: PgPool) {
    BadgeBuilder::new().slug("yearling").create(&db).await;
    let registered = registered_two_years_ago();
    let user = UserBuilder::new().created_at(registered).create(&db).await;
    MessageBuilder::new()
        .user_id(user.user_id)
        .created_at(in_year_after(registered))
        .create(&db)
        .await;

    distribute_yearlings(&db).await;
    distribute_yearlings(&db).await;

    assert_eq!(vec!["yearling".to_owned()], badges_of(user.user_id, &db).await);
    assert_eq!(1, badge_notifications(user.user_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn yearling_needs_activity_in_previous_calendar_year(db: PgPool) {
    BadgeBuilder::new().slug("yearling").create(&db).await;
    let registered = registered_two_years_ago();
    let inactive = UserBuilder::new().created_at(registered).create(&db).await;
    let voter = UserBuilder::new().created_at(registered).create(&db).await;
    let anonymous = MessageBuilder::new().created_at(registered).create(&db).await;

    let vote_id = upvote(&anonymous, voter.user_id, &db).await;
    sqlx::query("UPDATE votes SET created_at = $1 WHERE vote_id = $2")
        .bind(jiff_sqlx::DateTime::from(in_year_after(registered)))
        .bind(vote_id)
        .execute(&db)
        .await
        .unwrap();

    distribute_yearlings(&db).await;

    assert!(badges_of(inactive.user_id, &db).await.is_empty());
    assert_eq!(vec!["yearling".to_owned()], badges_of(voter.user_id, &db).await);
}
