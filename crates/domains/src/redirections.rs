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
use sqlx::{PgConnection, PgExecutor};

mod admin;

pub use admin::{
    AdminRedirectionColumn, AdminRedirectionPage, HTTP_STATUSES, RedirectionData, RedirectionRecord,
    create_redirection, delete_redirection, get_redirection, list_admin_redirections, update_redirection,
};

#[derive(Debug, Clone)]
pub struct Redirection {
    pub destination: String,
    pub http_status: i32,
}

pub async fn find(path: &str, db: impl PgExecutor<'_>) -> Result<Option<Redirection>, CoreError> {
    let redirection =
        sqlx::query_as!(Redirection, "SELECT destination, http_status FROM redirections WHERE path = $1", path)
            .fetch_optional(db)
            .await?;

    Ok(redirection)
}

pub async fn replace(path: &str, destination: &str, db: &mut PgConnection) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM redirections WHERE path = $1", destination)
        .execute(&mut *db)
        .await?;

    sqlx::query!(
        r#"
        INSERT INTO redirections (path, destination, http_status) VALUES ($1, $2, 301)
        ON CONFLICT (path) DO UPDATE SET destination = EXCLUDED.destination, http_status = 301
        "#,
        path,
        destination
    )
    .execute(&mut *db)
    .await?;

    Ok(())
}
