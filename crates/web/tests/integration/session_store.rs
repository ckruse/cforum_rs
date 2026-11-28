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

use std::collections::HashMap;

use cf_web::{MokaStore, PostgresStore};
use pretty_assertions::assert_eq;
use serde_json::json;
use sqlx::PgPool;
use tower_cookies::cookie::time::{Duration, OffsetDateTime};
use tower_sessions::session::{Id, Record};
use tower_sessions::{ExpiredDeletion, SessionStore};

fn record(value: &str, expires_in: Duration) -> Record {
    Record {
        id: Id::default(),
        data: HashMap::from([("value".to_owned(), json!(value))]),
        expiry_date: OffsetDateTime::now_utc() + expires_in,
    }
}

fn value(record: &Record) -> Option<&serde_json::Value> {
    record.data.get("value")
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn postgres_store_round_trip(pool: PgPool) {
    let store = PostgresStore::new(pool);
    let mut session = record("first", Duration::hours(1));

    store.create(&mut session).await.unwrap();
    let loaded = store.load(&session.id).await.unwrap().expect("session should exist");
    assert_eq!(Some(&json!("first")), value(&loaded));
    assert_eq!(session.expiry_date.unix_timestamp(), loaded.expiry_date.unix_timestamp());

    session.data.insert("value".to_owned(), json!("second"));
    store.save(&session).await.unwrap();
    let loaded = store.load(&session.id).await.unwrap().unwrap();
    assert_eq!(Some(&json!("second")), value(&loaded));

    store.delete(&session.id).await.unwrap();
    assert!(store.load(&session.id).await.unwrap().is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn postgres_store_ignores_and_deletes_expired_sessions(pool: PgPool) {
    let store = PostgresStore::new(pool.clone());
    let mut expired = record("expired", Duration::hours(-1));
    let mut valid = record("valid", Duration::hours(1));
    store.create(&mut expired).await.unwrap();
    store.create(&mut valid).await.unwrap();

    assert!(store.load(&expired.id).await.unwrap().is_none());

    store.delete_expired().await.unwrap();

    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM sessions")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(vec![valid.id.to_string()], ids);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_never_overwrites_existing_session(pool: PgPool) {
    let postgres = PostgresStore::new(pool);
    let moka = MokaStore::new(10);
    let stores: [(&str, &dyn SessionStore); 2] = [("postgres", &postgres), ("moka", &moka)];

    for (name, store) in stores {
        let mut existing = record("existing", Duration::hours(1));
        store.create(&mut existing).await.unwrap();

        let mut colliding = Record {
            id: existing.id,
            ..record("colliding", Duration::hours(1))
        };
        store.create(&mut colliding).await.unwrap();

        assert_ne!(existing.id, colliding.id, "{name}");

        let loaded = store.load(&existing.id).await.unwrap().unwrap();
        assert_eq!(Some(&json!("existing")), value(&loaded), "{name}");
    }
}

#[tokio::test]
async fn moka_store_expires_sessions() {
    let store = MokaStore::new(10);
    let mut expired = record("expired", Duration::hours(-1));
    store.create(&mut expired).await.unwrap();

    assert!(store.load(&expired.id).await.unwrap().is_none());
}
