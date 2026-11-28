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
use std::sync::Arc;

use cf_core::CoreError;
use jiff_sqlx::DateTime;
use sqlx::PgExecutor;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Author {
    pub user_id: i64,
    pub username: String,
    pub admin: bool,
    pub active: bool,
    pub score: i32,
    pub avatar_file_name: Option<String>,
    pub avatar_updated_at: Option<DateTime>,
}

pub trait HasAvatar {
    fn user_id(&self) -> i64;
    fn avatar_file_name(&self) -> Option<&str>;
    fn avatar_updated_at(&self) -> Option<&DateTime>;
}

impl HasAvatar for Author {
    fn user_id(&self) -> i64 {
        self.user_id
    }

    fn avatar_file_name(&self) -> Option<&str> {
        self.avatar_file_name.as_deref()
    }

    fn avatar_updated_at(&self) -> Option<&DateTime> {
        self.avatar_updated_at.as_ref()
    }
}

pub async fn load_authors(user_ids: &[i64], db: impl PgExecutor<'_>) -> Result<HashMap<i64, Arc<Author>>, CoreError> {
    if user_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let authors = sqlx::query_as!(
        Author,
        r#"
        SELECT user_id, username, admin, active, score, avatar_file_name, avatar_updated_at
        FROM users
        WHERE
            user_id = ANY($1)
            AND NOT in_deletion
        "#,
        user_ids
    )
    .fetch_all(db)
    .await?;

    Ok(authors
        .into_iter()
        .map(|author| (author.user_id, Arc::new(author)))
        .collect())
}

#[derive(Debug, Clone, Default)]
pub struct ContextCount {
    pub notifications: i64,
    pub mails: i64,
    pub cites: i64,
}

pub async fn count_infos(user_id: i64, db: impl PgExecutor<'_>) -> Result<ContextCount, CoreError> {
    sqlx::query_as!(
        ContextCount,
        r#"
        SELECT
            (SELECT COUNT(*) FROM notifications WHERE recipient_id = $1 AND is_read = false) AS "notifications!",
            (SELECT COUNT(*) FROM priv_messages WHERE owner_id = $1 AND is_read = false) AS "mails!",
            (
                SELECT COUNT(*)
                FROM cites c
                WHERE
                    NOT c.archived
                    AND NOT EXISTS (SELECT 1 FROM cites_votes v WHERE v.cite_id = c.cite_id AND v.user_id = $1)
            ) AS "cites!"
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}
