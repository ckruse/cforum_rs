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

use cf_domains::settings;
use cf_fixtures::{ForumBuilder, SettingsBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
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

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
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

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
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

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_settings_ignore_global_only_keys(pool: PgPool) {
    let forum = ForumBuilder::new().create(&pool).await;
    SettingsBuilder::new()
        .raw_options(serde_json::json!({ "max_image_filesize": "2" }))
        .create(&pool)
        .await;
    SettingsBuilder::new()
        .forum_id(forum.forum_id)
        .raw_options(serde_json::json!({ "max_image_filesize": "50", "pagination": "7" }))
        .create(&pool)
        .await;

    let loaded = settings::load_settings(&pool)
        .await
        .expect("loading settings should succeed");
    let forum_settings = settings::PreloadedSettings::new(loaded).get(Some(forum.forum_id));

    assert_eq!(Some(2), forum_settings.max_image_filesize);
    assert_eq!(Some(7), forum_settings.pagination);
}

fn admin_input(values: &[(&str, &str)], remove: &[&str]) -> settings::AdminInput {
    let mut form = values
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect::<Vec<_>>();

    form.extend(remove.iter().map(|key| ("remove".to_owned(), (*key).to_owned())));

    settings::AdminInput::from_form(form)
}

async fn save(pool: &PgPool, forum_id: Option<i64>, input: &settings::AdminInput, actor_id: i64) -> settings::Settings {
    let keys = settings::admin_keys(forum_id.is_some());
    let mode = match forum_id {
        Some(_) => settings::EmptyMode::Explicit,
        None => settings::EmptyMode::Remove,
    };

    let parsed = settings::parse_admin_options(input, &keys, &settings::Options::default(), mode).unwrap();
    let mut conn = pool.acquire().await.unwrap();

    settings::save_admin_options(forum_id, &parsed, actor_id, &mut conn)
        .await
        .unwrap()
}

async fn raw_options(pool: &PgPool, setting_id: i64) -> serde_json::Value {
    sqlx::query_scalar("SELECT options FROM settings WHERE setting_id = $1")
        .bind(setting_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn settings_audits(pool: &PgPool, setting_id: i64) -> Vec<(String, Option<i64>, serde_json::Value)> {
    sqlx::query_as(
        "SELECT act, user_id, contents FROM auditing WHERE relation = 'settings' AND relid = $1 ORDER BY auditing_id",
    )
    .bind(setting_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn save_admin_options_creates_and_updates_global_settings(pool: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&pool).await;

    let created = save(&pool, None, &admin_input(&[("pagination", "20"), ("motd", "Hallo")], &[]), admin.user_id).await;

    assert_eq!(None, created.forum_id);
    assert_eq!(None, created.user_id);
    assert_eq!(serde_json::json!({"pagination": 20, "motd": "Hallo"}), raw_options(&pool, created.setting_id).await);

    let updated = save(&pool, None, &admin_input(&[("max_threads", "10")], &["motd"]), admin.user_id).await;

    assert_eq!(created.setting_id, updated.setting_id);
    assert_eq!(serde_json::json!({"pagination": 20, "max_threads": 10}), raw_options(&pool, created.setting_id).await);

    let audits = settings_audits(&pool, created.setting_id).await;
    let acts = audits
        .iter()
        .map(|(act, user_id, _)| (act.as_str(), *user_id))
        .collect::<Vec<_>>();

    assert_eq!(vec![("create", Some(admin.user_id)), ("update", Some(admin.user_id))], acts);
    assert_eq!(serde_json::Value::Null, audits[0].2["forum_id"]);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn save_admin_options_stores_empty_overrides_for_forums(pool: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let forum = ForumBuilder::new().create(&pool).await;

    save(&pool, None, &admin_input(&[("subject_black_list", "spam"), ("motd", "Global")], &[]), admin.user_id).await;

    let input = admin_input(&[("subject_black_list", ""), ("motd", ""), ("links_white_list", "foo")], &[]);
    let settings = save(&pool, Some(forum.forum_id), &input, admin.user_id).await;

    assert_eq!(Some(forum.forum_id), settings.forum_id);
    assert_eq!(
        serde_json::json!({"subject_black_list": "", "motd": ""}),
        raw_options(&pool, settings.setting_id).await
    );

    let state = cf_fixtures::app_state(pool.clone()).await;
    let resolved = state.settings(Some(forum.forum_id));

    assert_eq!(Some(Vec::new()), resolved.subject_black_list);
    assert_eq!(Some(""), resolved.motd.as_deref());
    assert_eq!(Some(vec!["spam".to_owned()]), state.settings(None).subject_black_list);

    let audits = settings_audits(&pool, settings.setting_id).await;

    assert_eq!(serde_json::json!(forum.forum_id), audits[0].2["forum_id"]);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn save_admin_options_remove_falls_back_to_global(pool: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let forum = ForumBuilder::new().create(&pool).await;

    save(&pool, None, &admin_input(&[("pagination", "30")], &[]), admin.user_id).await;
    let settings = save(&pool, Some(forum.forum_id), &admin_input(&[("pagination", "10")], &[]), admin.user_id).await;

    let state = cf_fixtures::app_state(pool.clone()).await;
    assert_eq!(Some(10), state.settings(Some(forum.forum_id)).pagination);

    save(&pool, Some(forum.forum_id), &admin_input(&[("pagination", "10")], &["pagination"]), admin.user_id).await;

    assert_eq!(serde_json::json!({}), raw_options(&pool, settings.setting_id).await);

    state.reload_settings().await.unwrap();
    assert_eq!(Some(30), state.settings(Some(forum.forum_id)).pagination);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn save_admin_options_removes_empty_global_values(pool: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&pool).await;

    let settings =
        save(&pool, None, &admin_input(&[("pagination", "20"), ("motd", "Hallo")], &[]), admin.user_id).await;
    save(&pool, None, &admin_input(&[("pagination", ""), ("motd", " ")], &[]), admin.user_id).await;

    assert_eq!(serde_json::json!({}), raw_options(&pool, settings.setting_id).await);
}
