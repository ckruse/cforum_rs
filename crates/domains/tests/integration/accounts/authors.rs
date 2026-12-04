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

use cf_domains::accounts;
use cf_fixtures::{CiteBuilder, CiteVoteBuilder, NotificationBuilder, PrivMessageBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn load_authors_skips_users_in_deletion(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let deleted = UserBuilder::new().in_deletion(true).create(&db).await;

    let authors = accounts::load_authors(&[user.user_id, deleted.user_id], &db)
        .await
        .unwrap();

    assert!(authors.contains_key(&user.user_id));
    assert!(!authors.contains_key(&deleted.user_id));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn count_infos_counts_unread_notifications_and_mails_of_user(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    NotificationBuilder::new().recipient(&user).create(&db).await;
    NotificationBuilder::new().recipient(&user).create(&db).await;
    NotificationBuilder::new().recipient(&user).read(true).create(&db).await;
    NotificationBuilder::new().create(&db).await;

    PrivMessageBuilder::new().owner(&user).create(&db).await;
    PrivMessageBuilder::new().owner(&user).read(true).create(&db).await;
    PrivMessageBuilder::new().recipient_id(user.user_id).create(&db).await;

    let counts = accounts::count_infos(user.user_id, &db).await.unwrap();

    assert_eq!(2, counts.notifications);
    assert_eq!(1, counts.mails);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn count_infos_counts_undecided_cites_of_user(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    CiteBuilder::new().create(&db).await;
    CiteBuilder::new().archived(true).create(&db).await;
    let voted = CiteBuilder::new().create(&db).await;
    CiteVoteBuilder::new().cite(&voted).user(&user).create(&db).await;

    let counts = accounts::count_infos(user.user_id, &db).await.unwrap();

    assert_eq!(1, counts.cites);
}
