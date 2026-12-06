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

use std::path::{Path, PathBuf};

use cf_core::CoreError;
use cf_core::time::now_utc;
use cf_jobs::EnqueueOpts;
use jiff::SignedDuration;
use jiff_sqlx::DateTime;
use sqlx::{Connection, PgConnection, PgExecutor};

mod archive;
mod cleanup_job;
mod data;
mod export_ready_mailer_job;
mod user_export_job;

pub use cleanup_job::UserExportCleanupJob;
pub use export_ready_mailer_job::ExportReadyMailerJob;
pub use user_export_job::UserExportJob;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct UserExport {
    pub user_export_id: i64,
    pub user_id: i64,
    pub file_name: Option<String>,
    pub created_at: DateTime,
    pub finished_at: Option<DateTime>,
    pub expires_at: Option<DateTime>,
}

impl UserExport {
    pub fn is_pending(&self) -> bool {
        self.finished_at.is_none()
    }

    pub fn is_running(&self) -> bool {
        self.is_pending() && self.created_at.to_jiff() > now_utc() - SignedDuration::from_hours(24)
    }

    pub fn ready_file(&self) -> Option<&str> {
        let expires_at = self.expires_at?;

        if expires_at.to_jiff() <= now_utc() {
            return None;
        }

        self.file_name.as_deref()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Requested {
    Started,
    AlreadyRunning,
}

pub async fn get_export(user_id: i64, db: impl PgExecutor<'_>) -> Result<Option<UserExport>, CoreError> {
    sqlx::query_as!(UserExport, "SELECT * FROM user_exports WHERE user_id = $1", user_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn request_export(export_dir: &Path, user_id: i64, db: &mut PgConnection) -> Result<Requested, CoreError> {
    let mut tx = db.begin().await?;

    let previous_file =
        sqlx::query_scalar!("SELECT file_name FROM user_exports WHERE user_id = $1 FOR UPDATE", user_id)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();

    let started = sqlx::query_scalar!(
        r#"
        INSERT INTO user_exports (user_id)
        VALUES ($1)
        ON CONFLICT (user_id) DO UPDATE
        SET
            file_name = NULL,
            finished_at = NULL,
            expires_at = NULL,
            created_at = NOW() AT TIME ZONE 'utc'
        WHERE
            user_exports.finished_at IS NOT NULL
            OR user_exports.created_at < NOW() AT TIME ZONE 'utc' - INTERVAL '1 day'
        RETURNING user_export_id
        "#,
        user_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    if started.is_none() {
        return Ok(Requested::AlreadyRunning);
    }

    cf_jobs::enqueue(UserExportJob { user_id }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    if let Some(file_name) = previous_file {
        remove_file(export_dir, &file_name).await;
    }

    Ok(Requested::Started)
}

pub fn export_path(export_dir: &Path, file_name: &str) -> Option<PathBuf> {
    if file_name.is_empty() || file_name.starts_with('.') || file_name.contains(['/', '\\']) {
        return None;
    }

    Some(export_dir.join(file_name))
}

pub(crate) async fn remove_file(export_dir: &Path, file_name: &str) {
    let Some(path) = export_path(export_dir, file_name) else {
        return;
    };

    if let Err(error) = tokio::fs::remove_file(&path).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, path = %path.display(), "could not remove export");
    }
}
