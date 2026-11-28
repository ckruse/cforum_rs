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

use std::sync::Arc;

use async_trait::async_trait;
use sqlx::{PgConnection, PgPool};
use tower_sessions::cookie::time::OffsetDateTime;
use tower_sessions_core::session::{Id, Record};
use tower_sessions_core::{ExpiredDeletion, SessionStore, session_store};

#[derive(Clone, Debug)]
pub struct DynSessionStore(Arc<dyn SessionStore>);

impl DynSessionStore {
    pub fn new(store: impl SessionStore) -> Self {
        Self(Arc::new(store))
    }
}

#[async_trait]
impl SessionStore for DynSessionStore {
    async fn create(&self, session_record: &mut Record) -> session_store::Result<()> {
        self.0.create(session_record).await
    }

    async fn save(&self, session_record: &Record) -> session_store::Result<()> {
        self.0.save(session_record).await
    }

    async fn load(&self, session_id: &Id) -> session_store::Result<Option<Record>> {
        self.0.load(session_id).await
    }

    async fn delete(&self, session_id: &Id) -> session_store::Result<()> {
        self.0.delete(session_id).await
    }
}

#[derive(Clone, Debug)]
pub struct PostgresStore {
    pool: PgPool,
}

fn backend(error: sqlx::Error) -> session_store::Error {
    session_store::Error::Backend(error.to_string())
}

impl PostgresStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn id_exists(&self, conn: &mut PgConnection, id: &Id) -> session_store::Result<bool> {
        sqlx::query_scalar!("SELECT EXISTS(SELECT 1 FROM sessions WHERE id = $1) AS \"exists!\"", id.to_string())
            .fetch_one(conn)
            .await
            .map_err(backend)
    }

    async fn save_with_conn(&self, conn: &mut PgConnection, record: &Record) -> session_store::Result<()> {
        let data =
            serde_json::to_value(&record.data).map_err(|error| session_store::Error::Encode(error.to_string()))?;

        sqlx::query!(
            r#"
            INSERT INTO sessions (id, data, expiry_date)
            VALUES ($1, $2, $3)
            ON CONFLICT (id) DO UPDATE SET data = excluded.data, expiry_date = excluded.expiry_date
            "#,
            record.id.to_string(),
            data,
            to_timestamp(record.expiry_date)?
        )
        .execute(conn)
        .await
        .map_err(backend)?;

        Ok(())
    }
}

#[async_trait]
impl ExpiredDeletion for PostgresStore {
    async fn delete_expired(&self) -> session_store::Result<()> {
        sqlx::query("delete from sessions where expiry_date < now()")
            .execute(&self.pool)
            .await
            .map_err(backend)?;

        Ok(())
    }
}

#[async_trait]
impl SessionStore for PostgresStore {
    async fn create(&self, record: &mut Record) -> session_store::Result<()> {
        let mut tx = self.pool.begin().await.map_err(backend)?;

        while self.id_exists(&mut tx, &record.id).await? {
            record.id = Id::default();
        }
        self.save_with_conn(&mut tx, record).await?;

        tx.commit().await.map_err(backend)
    }

    async fn save(&self, record: &Record) -> session_store::Result<()> {
        let mut conn = self.pool.acquire().await.map_err(backend)?;
        self.save_with_conn(&mut conn, record).await
    }

    async fn load(&self, session_id: &Id) -> session_store::Result<Option<Record>> {
        let row = sqlx::query!(
            "SELECT data, expiry_date FROM sessions WHERE id = $1 AND expiry_date > NOW()",
            session_id.to_string()
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(backend)?;

        row.map(|row| {
            let data = serde_json::from_value(row.data).map_err(|e| session_store::Error::Decode(e.to_string()))?;
            let expiry_date = OffsetDateTime::from_unix_timestamp_nanos(row.expiry_date.to_jiff().as_nanosecond())
                .map_err(|e| session_store::Error::Decode(e.to_string()))?;

            Ok(Record {
                id: *session_id,
                data,
                expiry_date,
            })
        })
        .transpose()
    }

    async fn delete(&self, session_id: &Id) -> session_store::Result<()> {
        sqlx::query!("DELETE FROM sessions WHERE id = $1", session_id.to_string())
            .execute(&self.pool)
            .await
            .map_err(backend)?;

        Ok(())
    }
}

fn to_timestamp(time: OffsetDateTime) -> session_store::Result<jiff_sqlx::Timestamp> {
    jiff::Timestamp::from_nanosecond(time.unix_timestamp_nanos())
        .map(jiff_sqlx::Timestamp::from)
        .map_err(|error| session_store::Error::Encode(error.to_string()))
}
