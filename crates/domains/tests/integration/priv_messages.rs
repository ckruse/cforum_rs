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

use cf_core::CoreError;
use cf_domains::accounts::User;
use cf_domains::effects::Effects;
use cf_domains::live::LiveEvent;
use cf_domains::paths;
use cf_domains::priv_messages::{self, Column, NewPrivMessage};
use cf_domains::settings::Options;
use cf_fixtures::{PrivMessageBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn count_mails_counts_read_and_unread_of_owner(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    PrivMessageBuilder::new().owner(&user).create(&db).await;
    PrivMessageBuilder::new().owner(&user).create(&db).await;
    PrivMessageBuilder::new().owner(&user).read(true).create(&db).await;
    PrivMessageBuilder::new().recipient_id(user.user_id).create(&db).await;

    let counts = priv_messages::count_mails(user.user_id, &db).await.unwrap();

    assert_eq!(2, counts.unread);
    assert_eq!(1, counts.read);
}

fn new_mail(sender: &User, recipient: &User, thread_id: Option<i64>) -> NewPrivMessage {
    NewPrivMessage {
        sender_id: sender.user_id,
        sender_name: sender.username.clone(),
        recipient_id: recipient.user_id,
        recipient_name: recipient.username.clone(),
        subject: "Hallo".into(),
        body: "Wie geht's?".into(),
        thread_id,
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_stores_a_copy_for_sender_and_recipient(db: PgPool) {
    let sender = UserBuilder::new().create(&db).await;
    let recipient = UserBuilder::new().create(&db).await;

    let config = cf_fixtures::config();
    let defaults = Options::default();
    let mut conn = db.acquire().await.unwrap();

    let (created, effects) =
        priv_messages::create(&new_mail(&sender, &recipient, None), &defaults, &config, 0, &mut conn)
            .await
            .unwrap();

    let answer = new_mail(&recipient, &sender, Some(created.thread_id));
    let (answer, _) = priv_messages::create(&answer, &defaults, &config, 0, &mut conn)
        .await
        .unwrap();

    assert_eq!(
        effects,
        Effects::new().notify(LiveEvent::PrivMessageCreated {
            user_id: recipient.user_id,
            sender: sender.username.clone(),
            subject: "Hallo".to_owned(),
            path: paths::mail_url(&config, created.thread_id, created.foreign_id),
        })
    );

    let own = priv_messages::get(sender.user_id, created.own_id, &db)
        .await
        .unwrap()
        .unwrap();
    let foreign = priv_messages::get(recipient.user_id, created.foreign_id, &db)
        .await
        .unwrap()
        .unwrap();

    assert_eq!((true, false), (own.is_read, foreign.is_read));
    assert_eq!(created.thread_id, foreign.thread_id);
    assert_eq!(created.thread_id, answer.thread_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_conversations_shows_newest_mail_per_thread_filtered_by_partner(db: PgPool) {
    let owner = UserBuilder::new().create(&db).await;

    PrivMessageBuilder::new()
        .owner(&owner)
        .thread_id(1)
        .recipient_id(owner.user_id)
        .sender_name("Alice")
        .subject("alt")
        .read(true)
        .create(&db)
        .await;
    let newest = PrivMessageBuilder::new()
        .owner(&owner)
        .thread_id(1)
        .recipient_id(owner.user_id)
        .sender_name("Alice")
        .subject("neu")
        .create(&db)
        .await;
    PrivMessageBuilder::new()
        .owner(&owner)
        .thread_id(2)
        .recipient_id(owner.user_id)
        .sender_name("Bob")
        .create(&db)
        .await;

    let mut conn = db.acquire().await.unwrap();
    let listed =
        priv_messages::list_conversations(owner.user_id, Some("Alice"), Column::CreatedAt, true, 1, 10, &mut conn)
            .await
            .unwrap()
            .unwrap();

    assert_eq!(1, listed.total);
    assert_eq!(
        vec![(newest.priv_message_id, 2, true)],
        listed
            .conversations
            .iter()
            .map(|c| (c.priv_message_id, c.messages, c.unread))
            .collect::<Vec<_>>()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_thread_keeps_the_partners_copies(db: PgPool) {
    let sender = UserBuilder::new().create(&db).await;
    let recipient = UserBuilder::new().create(&db).await;

    let config = cf_fixtures::config();
    let mut conn = db.acquire().await.unwrap();

    let (created, _) =
        priv_messages::create(&new_mail(&sender, &recipient, None), &Options::default(), &config, 0, &mut conn)
            .await
            .unwrap();

    priv_messages::delete_thread(sender.user_id, created.thread_id, &db)
        .await
        .unwrap();

    assert!(
        priv_messages::get_thread(sender.user_id, created.thread_id, true, &db)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        1,
        priv_messages::get_thread(recipient.user_id, created.thread_id, true, &db)
            .await
            .unwrap()
            .len()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_rejects_mails_to_oneself(db: PgPool) {
    let sender = UserBuilder::new().create(&db).await;

    let config = cf_fixtures::config();
    let mut conn = db.acquire().await.unwrap();
    let result =
        priv_messages::create(&new_mail(&sender, &sender, None), &Options::default(), &config, 0, &mut conn).await;

    assert!(matches!(result, Err(CoreError::Validation(_))));
}
