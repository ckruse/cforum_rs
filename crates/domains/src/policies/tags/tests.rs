use jiff::Timestamp;
use jiff::tz::TimeZone;
use jiff_sqlx::ToSqlx;

use super::*;
use crate::accounts::SessionUser;

fn user(admin: bool, badges: Vec<BadgeType>) -> SessionUser {
    let ts = "2024-01-01T12:05:00Z"
        .parse::<Timestamp>()
        .unwrap()
        .to_zoned(TimeZone::UTC)
        .datetime()
        .to_sqlx();

    SessionUser {
        user_id: 1,
        username: "user1".to_owned(),
        email: None,
        admin,
        active: true,
        created_at: ts,
        updated_at: ts,
        avatar_file_name: None,
        avatar_content_type: None,
        avatar_file_size: None,
        avatar_updated_at: None,
        score: 10,
        activity: 0,
        last_visit: None,
        session_version: 1,
        unconfirmed: false,
        badges,
        global_moderator: false,
        permissions: Vec::new(),
        settings: None,
    }
}

fn allowed(user: &SessionUser) -> bool {
    CreateTag::new(Actor::new(Some(user), None)).allowed()
}

#[test]
fn anonymous_users_may_not_create_tags() {
    assert!(!CreateTag::new(Actor::default()).allowed());
}

#[test]
fn users_without_badge_may_not_create_tags() {
    assert!(!allowed(&user(false, Vec::new())));
    assert!(!allowed(&user(false, vec![BadgeType::Upvote])));
}

#[test]
fn badge_holders_and_admins_may_create_tags() {
    assert!(allowed(&user(false, vec![BadgeType::CreateTag])));
    assert!(allowed(&user(false, vec![BadgeType::ModeratorTools])));
    assert!(allowed(&user(true, Vec::new())));
}

#[test]
fn only_admins_and_moderators_may_edit_tags() {
    assert!(!EditTag::new(Actor::new(Some(&user(false, vec![BadgeType::CreateTag])), None)).allowed());
    assert!(EditTag::new(Actor::new(Some(&user(false, vec![BadgeType::ModeratorTools])), None)).allowed());
    assert!(EditTag::new(Actor::new(Some(&user(true, Vec::new())), None)).allowed());
}

#[test]
fn synonym_badge_holders_may_edit_synonyms() {
    assert!(!EditTagSynonyms::new(Actor::new(Some(&user(false, vec![BadgeType::CreateTag])), None)).allowed());
    assert!(EditTagSynonyms::new(Actor::new(Some(&user(false, vec![BadgeType::CreateTagSynonym])), None)).allowed());
    assert!(EditTagSynonyms::new(Actor::new(Some(&user(false, vec![BadgeType::ModeratorTools])), None)).allowed());
}
