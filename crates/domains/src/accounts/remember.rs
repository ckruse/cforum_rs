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
use jiff_sqlx::ToSqlx;
use sqlx::{PgExecutor, PgPool};

use super::{generate_token, hash_token};

mod clean_tokens_job;

pub use clean_tokens_job::CleanTokensJob;

pub struct Info {
    pub user_id: i64,
    pub session_version: i32,
}

pub async fn get_info_by_auth_token(token: &str, db: &PgPool) -> Result<Option<Info>, CoreError> {
    let hashed_token = hash_token(token);

    sqlx::query_as!(
        Info,
        r#"
        SELECT remember_tokens.user_id, session_version
        FROM remember_tokens
        INNER JOIN users USING (user_id)
        WHERE
            users.active = true
            AND NOT users.in_deletion
            AND token_hash = $1
            AND (
                (replaced_at IS NULL AND expires_at > NOW())
                OR replaced_at > NOW() - interval '60 seconds'
            )
        "#,
        hashed_token
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn create_auth_token(user_id: i64, expires_at: jiff::Timestamp, db: &PgPool) -> Result<String, CoreError> {
    let (rand_token, hash) = generate_token();

    sqlx::query!(
        r#"
        INSERT INTO remember_tokens (user_id, token_hash, expires_at)
        VALUES ($1, $2, $3)
        "#,
        user_id,
        hash,
        expires_at.to_sqlx()
    )
    .execute(db)
    .await?;

    Ok(rand_token)
}

pub async fn rotate_auth_token(
    old_token: &str,
    expires_at: jiff::Timestamp,
    db: &PgPool,
) -> Result<Option<String>, CoreError> {
    let mut tx = db.begin().await?;

    let user_id = sqlx::query_scalar!(
        r#"
        UPDATE remember_tokens
        SET replaced_at = NOW()
        WHERE
            token_hash = $1
            AND replaced_at IS NULL
            AND expires_at > NOW()
        RETURNING user_id
        "#,
        hash_token(old_token)
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(user_id) = user_id else {
        // token is already rotated, don't do anything
        return Ok(None);
    };

    let (new_token, hash) = generate_token();

    sqlx::query!(
        r#"
        INSERT INTO remember_tokens (user_id, token_hash, expires_at)
        VALUES ($1, $2, $3)
        "#,
        user_id,
        hash,
        expires_at.to_sqlx()
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(Some(new_token))
}

pub async fn reset_auth_token(token: &str, db: &PgPool) -> Result<(), CoreError> {
    let hash = hash_token(token);

    sqlx::query!("DELETE FROM remember_tokens WHERE token_hash = $1", hash)
        .execute(db)
        .await?;

    Ok(())
}

pub async fn delete_all_tokens(user_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM remember_tokens WHERE user_id = $1", user_id)
        .execute(db)
        .await?;

    Ok(())
}
