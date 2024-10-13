use cf_domains::settings;
use cf_fixtures::{ForumBuilder, SettingsBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
async fn load_forum_settings_loads_forum_settings(pool: PgPool) {
    let forum = ForumBuilder::new().create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;

    let settings = SettingsBuilder::new().forum_id(forum.forum_id).create(&pool).await;
    SettingsBuilder::new().create(&pool).await;
    SettingsBuilder::new().user_id(user.user_id).create(&pool).await;

    let loaded = settings::load_forum_settings(forum.forum_id, &pool)
        .await
        .expect("loading settings should succeed");

    assert!(loaded.is_some());

    let loaded = loaded.unwrap();

    assert_eq!(loaded.setting_id, settings.setting_id)
}

#[sqlx::test(migrations = "../../migrations")]
async fn load_forum_returns_none_if_none_exists(pool: PgPool) {
    let forum = ForumBuilder::new().create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;

    SettingsBuilder::new().create(&pool).await;
    SettingsBuilder::new().user_id(user.user_id).create(&pool).await;

    let loaded = settings::load_forum_settings(forum.forum_id, &pool)
        .await
        .expect("loading settings should succeed");

    assert!(loaded.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
async fn load_user_settings_loads_user_settings(pool: PgPool) {
    let forum = ForumBuilder::new().create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;

    let settings = SettingsBuilder::new().user_id(user.user_id).create(&pool).await;
    SettingsBuilder::new().create(&pool).await;
    SettingsBuilder::new().forum_id(forum.forum_id).create(&pool).await;

    let loaded = settings::load_user_settings(user.user_id, &pool)
        .await
        .expect("loading settings should succeed");

    assert!(loaded.is_some());

    let loaded = loaded.unwrap();

    assert_eq!(loaded.setting_id, settings.setting_id);
}

#[sqlx::test(migrations = "../../migrations")]
async fn load_user_settings_loads_none_if_none_exists(pool: PgPool) {
    let forum = ForumBuilder::new().create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;

    SettingsBuilder::new().create(&pool).await;
    SettingsBuilder::new().forum_id(forum.forum_id).create(&pool).await;

    let loaded = settings::load_user_settings(user.user_id, &pool)
        .await
        .expect("loading settings should succeed");

    assert!(loaded.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
async fn load_global_settings_loads_global_settings(pool: PgPool) {
    let forum = ForumBuilder::new().create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;

    SettingsBuilder::new().user_id(user.user_id).create(&pool).await;
    let settings = SettingsBuilder::new().create(&pool).await;
    SettingsBuilder::new().forum_id(forum.forum_id).create(&pool).await;

    let loaded = settings::load_global_settings(&pool)
        .await
        .expect("loading settings should succeed");

    assert!(loaded.is_some());

    let loaded = loaded.unwrap();

    assert_eq!(loaded.setting_id, settings.setting_id);
}

#[sqlx::test(migrations = "../../migrations")]
async fn load_global_settings_loads_none_if_none_exists(pool: PgPool) {
    let forum = ForumBuilder::new().create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;

    SettingsBuilder::new().user_id(user.user_id).create(&pool).await;
    SettingsBuilder::new().forum_id(forum.forum_id).create(&pool).await;

    let loaded = settings::load_global_settings(&pool)
        .await
        .expect("loading settings should succeed");

    assert!(loaded.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
async fn load_settings_loads_all_non_user_settings(pool: PgPool) {
    let forum = ForumBuilder::new().create(&pool).await;
    let forum1 = ForumBuilder::new().create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;

    SettingsBuilder::new().user_id(user.user_id).create(&pool).await;
    let settings = SettingsBuilder::new().create(&pool).await;
    let fsettings = SettingsBuilder::new().forum_id(forum.forum_id).create(&pool).await;
    let fsettings1 = SettingsBuilder::new().forum_id(forum1.forum_id).create(&pool).await;

    let result = settings::load_settings(&pool)
        .await
        .expect("loading settings should succeed");

    assert!(result.iter().any(|s| s.setting_id == settings.setting_id));
    assert!(result.iter().any(|s| s.setting_id == fsettings.setting_id));
    assert!(result.iter().any(|s| s.setting_id == fsettings1.setting_id));
    assert_eq!(3, result.len());
}
