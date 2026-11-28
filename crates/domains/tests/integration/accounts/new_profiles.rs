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

use cf_domains::accounts::{self, User};
use cf_fixtures::{ForumBuilder, MessageBuilder, OptionsBuilder, SettingsBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::days_ago;

async fn with_url(db: &PgPool, user: User) -> User {
    let options = OptionsBuilder::new()
        .url(Some("https://spam.example/".to_owned()))
        .build();

    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(options)
        .create(db)
        .await;

    user
}

async fn listed_ids(db: &PgPool) -> Vec<i64> {
    let mut conn = db.acquire().await.unwrap();

    accounts::list_new_profiles(1, 50, &mut conn)
        .await
        .unwrap()
        .unwrap()
        .profiles
        .into_iter()
        .map(|profile| profile.user_id)
        .collect()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_profiles_list_unpublished_personal_data(db: PgPool) {
    let user = UserBuilder::new().username("Spam").create(&db).await;
    let options = OptionsBuilder::new()
        .description(Some("Kauft!".to_owned()))
        .jabber_id(Some("spam@jabber.example".to_owned()))
        .twitter_handle(Some("spam".to_owned()))
        .mastodon(Some("@spam@mastodon.example".to_owned()))
        .build();

    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(options)
        .create(&db)
        .await;

    let mut conn = db.acquire().await.unwrap();
    let page = accounts::list_new_profiles(1, 50, &mut conn).await.unwrap().unwrap();

    assert_eq!(1, page.total);
    assert_eq!(1, page.pages);

    let profile = &page.profiles[0];

    assert_eq!(user.user_id, profile.user_id);
    assert_eq!("Spam", profile.username);
    assert_eq!(None, profile.url);
    assert_eq!(Some("Kauft!"), profile.description.as_deref());
    assert_eq!(Some("spam@jabber.example"), profile.jabber_id.as_deref());
    assert_eq!(Some("spam"), profile.twitter_handle.as_deref());
    assert_eq!(Some("@spam@mastodon.example"), profile.mastodon.as_deref());
    assert_eq!(1, accounts::count_new_profiles(&db).await.unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_profiles_list_users_with_only_mastodon(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let options = OptionsBuilder::new()
        .mastodon(Some("@spam@mastodon.example".to_owned()))
        .build();

    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(options)
        .create(&db)
        .await;

    assert_eq!(vec![user.user_id], listed_ids(&db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_profiles_skip_public_inactive_deleted_and_empty_profiles(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;

    let public = with_url(&db, UserBuilder::new().create(&db).await).await;

    MessageBuilder::new()
        .thread(&thread)
        .user_id(public.user_id)
        .created_at(days_ago(8))
        .create(&db)
        .await;

    with_url(&db, UserBuilder::new().active(false).create(&db).await).await;
    with_url(&db, UserBuilder::new().in_deletion(true).create(&db).await).await;

    let empty = UserBuilder::new().create(&db).await;
    let options = OptionsBuilder::new().url(Some(String::new())).build();

    SettingsBuilder::new()
        .user_id(empty.user_id)
        .options(options)
        .create(&db)
        .await;

    UserBuilder::new().create(&db).await;

    assert_eq!(Vec::<i64>::new(), listed_ids(&db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_profiles_keep_users_with_only_young_deleted_or_draft_messages(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;

    let young = with_url(&db, UserBuilder::new().create(&db).await).await;

    MessageBuilder::new()
        .thread(&thread)
        .user_id(young.user_id)
        .created_at(days_ago(6))
        .create(&db)
        .await;

    let deleted = with_url(&db, UserBuilder::new().create(&db).await).await;

    MessageBuilder::new()
        .thread(&thread)
        .user_id(deleted.user_id)
        .created_at(days_ago(8))
        .deleted(true)
        .create(&db)
        .await;

    let draft = with_url(&db, UserBuilder::new().create(&db).await).await;

    MessageBuilder::new()
        .thread(&thread)
        .user_id(draft.user_id)
        .created_at(days_ago(8))
        .draft(true)
        .create(&db)
        .await;

    let mut ids = listed_ids(&db).await;
    ids.sort();

    assert_eq!(vec![young.user_id, deleted.user_id, draft.user_id], ids);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_profiles_are_sorted_newest_first_and_paginated(db: PgPool) {
    let old = with_url(&db, UserBuilder::new().created_at(days_ago(3)).create(&db).await).await;
    let new = with_url(&db, UserBuilder::new().created_at(days_ago(1)).create(&db).await).await;

    let mut conn = db.acquire().await.unwrap();
    let first = accounts::list_new_profiles(1, 1, &mut conn).await.unwrap().unwrap();
    let second = accounts::list_new_profiles(2, 1, &mut conn).await.unwrap().unwrap();

    assert_eq!(2, first.total);
    assert_eq!(2, first.pages);
    assert_eq!(vec![new.user_id], first.profiles.iter().map(|p| p.user_id).collect::<Vec<_>>());
    assert_eq!(vec![old.user_id], second.profiles.iter().map(|p| p.user_id).collect::<Vec<_>>());
    assert!(accounts::list_new_profiles(3, 1, &mut conn).await.unwrap().is_none());
}
