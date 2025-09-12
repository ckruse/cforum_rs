use cf_domains::cites::{self, Cite, CiteChanges, CiteInput, CiteQuery, CiteVoteType, NewCite};
use cf_domains::settings::Options;
use cf_fixtures::{CiteBuilder, CiteVoteBuilder, ForumBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn cite_ids(cites: &[Cite]) -> Vec<i64> {
    cites.iter().map(|c| c.cite_id).collect()
}

async fn vote_types(cite_id: i64, db: &PgPool) -> Vec<Option<CiteVoteType>> {
    let cite = CiteQuery::new()
        .cite_id(cite_id)
        .with_votes(true)
        .fetch_optional(db)
        .await
        .unwrap()
        .unwrap();

    cite.votes.into_iter().map(|v| v.vote_type).collect()
}

#[sqlx::test(migrations = "../../migrations")]
async fn filters_by_archived_state_newest_first(db: PgPool) {
    let older = CiteBuilder::new().archived(true).create(&db).await;
    let newer = CiteBuilder::new().archived(true).create(&db).await;
    CiteBuilder::new().create(&db).await;

    let cites = CiteQuery::new().archived(true).fetch_all(&db).await.unwrap();

    assert_eq!(cite_ids(&cites), vec![newer.cite_id, older.cite_id]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn not_voted_by_skips_voted_cites(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let voted = CiteBuilder::new().create(&db).await;
    let undecided = CiteBuilder::new().create(&db).await;
    CiteVoteBuilder::new().cite(&voted).user(&user).create(&db).await;

    let cites = CiteQuery::new()
        .not_voted_by(user.user_id)
        .fetch_all(&db)
        .await
        .unwrap();

    assert_eq!(cite_ids(&cites), vec![undecided.cite_id]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn fetch_page_paginates_and_rejects_overflow(db: PgPool) {
    let first = CiteBuilder::new().create(&db).await;
    let second = CiteBuilder::new().create(&db).await;
    let third = CiteBuilder::new().create(&db).await;

    let page = CiteQuery::new().fetch_page(Some(1), 2, &db).await.unwrap().unwrap();
    assert_eq!(cite_ids(&page.cites), vec![third.cite_id, second.cite_id]);
    assert_eq!((page.total, page.pages), (3, 2));

    let page = CiteQuery::new().fetch_page(Some(2), 2, &db).await.unwrap().unwrap();
    assert_eq!(cite_ids(&page.cites), vec![first.cite_id]);

    assert!(CiteQuery::new().fetch_page(Some(3), 2, &db).await.unwrap().is_none());
}

#[sqlx::test(migrations = "../../migrations")]
async fn loads_relations_only_when_requested(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let creator = UserBuilder::new().create(&db).await;
    let voter = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;

    let cite = CiteBuilder::new()
        .user(&user)
        .creator(&creator)
        .message(&message)
        .create(&db)
        .await;
    CiteVoteBuilder::new().cite(&cite).user(&voter).create(&db).await;

    let loaded = CiteQuery::new()
        .cite_id(cite.cite_id)
        .with_votes(true)
        .with_users(true)
        .with_message(true)
        .fetch_optional(&db)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(loaded.votes.iter().map(|v| v.user_id).collect::<Vec<_>>(), vec![voter.user_id]);
    assert_eq!(loaded.user.map(|u| u.user_id), Some(user.user_id));
    assert_eq!(loaded.creator_user.map(|u| u.user_id), Some(creator.user_id));

    let loaded_message = loaded.message.unwrap();
    assert_eq!(loaded_message.message.message_id, message.message_id);
    assert_eq!(loaded_message.thread.thread_id, thread.thread_id);

    let bare = CiteQuery::new()
        .cite_id(cite.cite_id)
        .fetch_optional(&db)
        .await
        .unwrap()
        .unwrap();

    assert!(bare.votes.is_empty());
    assert!(bare.user.is_none());
    assert!(bare.creator_user.is_none());
    assert!(bare.message.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
async fn vote_sets_takes_back_and_replaces_votes(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let cite = CiteBuilder::new().create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    cites::vote(cite.cite_id, user.user_id, CiteVoteType::Up, &mut conn)
        .await
        .unwrap();
    assert_eq!(vote_types(cite.cite_id, &db).await, vec![Some(CiteVoteType::Up)]);

    cites::vote(cite.cite_id, user.user_id, CiteVoteType::Down, &mut conn)
        .await
        .unwrap();
    assert_eq!(vote_types(cite.cite_id, &db).await, vec![Some(CiteVoteType::Down)]);

    cites::vote(cite.cite_id, user.user_id, CiteVoteType::Down, &mut conn)
        .await
        .unwrap();
    assert_eq!(vote_types(cite.cite_id, &db).await, vec![]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn create_takes_author_from_quoted_message_and_upvotes(db: PgPool) {
    let config = cf_fixtures::config();
    let author = UserBuilder::new().create(&db).await;
    let creator = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().slug("html").create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/23/zitat")
        .create(&db)
        .await;
    let message = MessageBuilder::new()
        .thread(&thread)
        .user_id(author.user_id)
        .create(&db)
        .await;

    let input = CiteInput {
        url: cf_domains::paths::message_url(&config, Some(&forum), &thread, message.message_id),
        author: String::new(),
        cite: "Ein Zitat".to_owned(),
    };

    let (errors, source) = cites::validate(&input, &config, &Options::default(), &[forum.forum_id], None, &db)
        .await
        .unwrap();
    assert!(errors.is_empty());

    let new_cite = NewCite {
        input,
        creator: creator.username.clone(),
        creator_user_id: creator.user_id,
        source,
    };

    let mut conn = db.acquire().await.unwrap();
    let cite = cites::create(&new_cite, &mut conn).await.unwrap();

    assert_eq!(
        (cite.author.as_str(), cite.user_id, cite.message_id, cite.cite_date),
        (message.author.as_str(), Some(author.user_id), Some(message.message_id), message.created_at)
    );
    assert_eq!(vote_types(cite.cite_id, &db).await, vec![Some(CiteVoteType::Up)]);

    let audits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM auditing WHERE relation = 'cites' AND relid = $1 AND act = 'create'")
            .bind(cite.cite_id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(audits, 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn update_with_external_url_unlinks_message(db: PgPool) {
    let admin = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let cite = CiteBuilder::new().message(&message).create(&db).await;

    let changes = CiteChanges {
        input: CiteInput {
            url: "https://example.org/".to_owned(),
            author: "Jemand".to_owned(),
            cite: "Geändert".to_owned(),
        },
        creator: "Einreicher".to_owned(),
        source: None,
    };

    let mut conn = db.acquire().await.unwrap();
    let updated = cites::update(&cite, &changes, admin.user_id, &mut conn).await.unwrap();

    assert_eq!(
        (updated.url.as_str(), updated.author.as_str(), updated.message_id, updated.user_id),
        ("https://example.org/", "Jemand", None, None)
    );

    let audits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM auditing WHERE relation = 'cites' AND relid = $1 AND act = 'update'")
            .bind(cite.cite_id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(audits, 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn delete_removes_cite_with_votes_and_audits(db: PgPool) {
    let admin = UserBuilder::new().create(&db).await;
    let voter = UserBuilder::new().create(&db).await;
    let cite = CiteBuilder::new().create(&db).await;
    CiteVoteBuilder::new().cite(&cite).user(&voter).create(&db).await;

    let mut conn = db.acquire().await.unwrap();
    cites::delete(&cite, admin.user_id, &mut conn).await.unwrap();

    assert!(
        CiteQuery::new()
            .cite_id(cite.cite_id)
            .fetch_optional(&db)
            .await
            .unwrap()
            .is_none()
    );

    let votes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM cites_votes WHERE cite_id = $1")
        .bind(cite.cite_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(votes, 0);

    let audits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM auditing WHERE relation = 'cites' AND relid = $1 AND act = 'destroy'")
            .bind(cite.cite_id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(audits, 1);
}
