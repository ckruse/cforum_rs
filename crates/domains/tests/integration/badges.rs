use cf_domains::badges::{NewMessageBadgeDistributorJob, VoteBadgeDistributorJob};
use cf_domains::messages::Message;
use cf_domains::messages::votes::{self, VoteType};
use cf_domains::settings::Options;
use cf_fixtures::{BadgeBuilder, MessageBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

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

async fn badge_audits(db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM auditing WHERE relation = 'badges_users' AND act = 'badge-gained'")
        .fetch_one(db)
        .await
        .unwrap()
}

async fn upvote(message: &Message, user_id: i64, db: &PgPool) -> i64 {
    let mut conn = db.acquire().await.unwrap();
    votes::vote(message, user_id, VoteType::Up, &Options::default(), &mut conn)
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

#[sqlx::test(migrations = "../../migrations")]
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
    assert_eq!(2, badge_audits(&db).await);
}

#[sqlx::test(migrations = "../../migrations")]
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

#[sqlx::test(migrations = "../../migrations")]
async fn withdrawn_votes_grant_nothing(db: PgPool) {
    BadgeBuilder::new().slug("enthusiast").create(&db).await;
    let voter = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().create(&db).await;

    let vote_id = upvote(&message, voter.user_id, &db).await;
    let mut conn = db.acquire().await.unwrap();
    votes::vote(&message, voter.user_id, VoteType::Up, &Options::default(), &mut conn)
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

#[sqlx::test(migrations = "../../migrations")]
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

#[sqlx::test(migrations = "../../migrations")]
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
