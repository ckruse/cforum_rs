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
use cf_jobs::EnqueueOpts;
use sqlx::{Connection, PgConnection, PgExecutor};

use super::User;
use crate::auditing::{self, Act};
use crate::effects::Effects;
use crate::live::Affected;

mod delete_user_job;
mod user_cleanup_job;

pub use delete_user_job::DeleteUserJob;
pub use user_cleanup_job::UserCleanupJob;

pub async fn delete_user(
    user_id: i64,
    act: Act,
    actor_id: Option<i64>,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    let mut tx = db.begin().await?;

    let user = sqlx::query_as!(
        User,
        r#"
        UPDATE users
        SET active = false, in_deletion = true, session_version = session_version + 1
        WHERE user_id = $1 AND NOT in_deletion AND NOT protected
        RETURNING *
        "#,
        user_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(user) = user else {
        return Ok(Effects::new());
    };

    auditing::audit(&user, act, actor_id, &mut tx).await?;

    sqlx::query!("DELETE FROM remember_tokens WHERE user_id = $1", user_id)
        .execute(&mut *tx)
        .await?;

    cf_jobs::enqueue(DeleteUserJob { user_id }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    Ok(Effects::new().access_changed(Affected::Users(vec![user_id])))
}

pub async fn is_last_admin(user_id: i64, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT u.admin AND NOT EXISTS (
            SELECT 1 FROM users o
            WHERE
                o.admin
                AND o.active
                AND NOT o.in_deletion
                AND o.user_id <> u.user_id
        ) AS "last_admin!"
        FROM users u
        WHERE u.user_id = $1
        "#,
        user_id
    )
    .fetch_optional(db)
    .await
    .map(|last_admin| last_admin.unwrap_or(false))
    .map_err(CoreError::from)
}
