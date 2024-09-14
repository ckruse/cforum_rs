use cf_domains::accounts::{self, SessionUserTrait};
use cf_domains::groups::{Permission, PermissionType};
use cf_fixtures::{
    BadgeBuilder, BadgeUserBuilder, ForumBuilder, GroupBuilder, GroupUserBuilder, PermissionBuilder, UserBuilder,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn give_moderator_badge(user_id: i64, active: bool, db: &PgPool) {
    let badge = BadgeBuilder::new().badge_type("moderator_tools").create(db).await;
    BadgeUserBuilder::new(user_id, badge.badge_id)
        .active(active)
        .create(db)
        .await;
}

fn permission_ids(permissions: &[Permission]) -> Vec<i64> {
    let mut ids: Vec<i64> = permissions.iter().map(|p| p.forum_group_permission_id).collect();
    ids.sort_unstable();
    ids
}

#[sqlx::test(migrations = "../../migrations")]
async fn session_user_is_moderator_with_active_badge(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    give_moderator_badge(user.user_id, true, &db).await;

    let su = accounts::get_session_user(user.user_id, &db).await.unwrap().unwrap();
    let mut conn = db.acquire().await.unwrap();

    assert!(su.moderator);
    assert!(su.is_moderator(&mut conn).await.unwrap());
    assert!(user.is_moderator(&mut conn).await.unwrap());
}

#[sqlx::test(migrations = "../../migrations")]
async fn inactive_badge_does_not_make_moderator(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    give_moderator_badge(user.user_id, false, &db).await;

    let su = accounts::get_session_user(user.user_id, &db).await.unwrap().unwrap();
    let mut conn = db.acquire().await.unwrap();

    assert!(!su.moderator);
    assert!(!su.is_moderator(&mut conn).await.unwrap());
    assert!(!user.is_moderator(&mut conn).await.unwrap());
}

#[sqlx::test(migrations = "../../migrations")]
async fn session_user_has_permissions_of_own_groups(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;

    let own_group = GroupBuilder::new().create(&db).await;
    let other_group = GroupBuilder::new().create(&db).await;
    GroupUserBuilder::new(own_group.group_id, user.user_id)
        .create(&db)
        .await;

    let read = PermissionBuilder::new(own_group.group_id, forum.forum_id, PermissionType::Read)
        .create(&db)
        .await;
    let write = PermissionBuilder::new(own_group.group_id, forum.forum_id, PermissionType::Write)
        .create(&db)
        .await;
    PermissionBuilder::new(other_group.group_id, forum.forum_id, PermissionType::Moderate)
        .create(&db)
        .await;

    let expected = permission_ids(&[read, write]);

    let su = accounts::get_session_user(user.user_id, &db).await.unwrap().unwrap();
    let mut conn = db.acquire().await.unwrap();

    assert_eq!(expected, permission_ids(&su.permissions));
    assert_eq!(expected, permission_ids(&su.permissions(&mut conn).await.unwrap()));
    assert_eq!(expected, permission_ids(&user.permissions(&mut conn).await.unwrap()));
}

#[sqlx::test(migrations = "../../migrations")]
async fn confirmation_state(db: PgPool) {
    let now = Timestamp::now().to_zoned(TimeZone::UTC).datetime();

    let legacy = UserBuilder::new().create(&db).await;
    let pending = UserBuilder::new().confirmation_sent_at(now).create(&db).await;
    let confirmed = UserBuilder::new()
        .confirmation_sent_at(now)
        .confirmed_at(now)
        .create(&db)
        .await;

    for (user, is_confirmed, unconfirmed) in [(legacy, true, false), (pending, false, true), (confirmed, true, false)] {
        let su = accounts::get_session_user(user.user_id, &db).await.unwrap().unwrap();

        assert_eq!(is_confirmed, user.is_confirmed(), "is_confirmed for {}", user.username);
        assert_eq!(unconfirmed, su.unconfirmed, "unconfirmed for {}", user.username);
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn no_session_user_for_inactive_user(db: PgPool) {
    let user = UserBuilder::new().active(false).create(&db).await;
    assert!(accounts::get_session_user(user.user_id, &db).await.unwrap().is_none());
    assert!(accounts::get_active_user(user.user_id, &db).await.unwrap().is_none());
}
