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
use sqlx::PgPool;

use super::records::{self, NewMedium};
use super::{
    MediaError, ResizeImageJob, Version, inspect, is_delivered, is_scalable, new_file_name, path, remove, store,
};

const GUEST_UPLOADS_PER_HOUR: i64 = 30;
const MAX_ORIG_NAME_CHARS: usize = 255;

#[derive(Debug, thiserror::Error)]
pub enum UploadError {
    #[error(transparent)]
    Invalid(#[from] MediaError),
    #[error(transparent)]
    Failed(#[from] CoreError),
}

impl From<std::io::Error> for UploadError {
    fn from(error: std::io::Error) -> Self {
        Self::Failed(CoreError::General(error.to_string()))
    }
}

pub struct Served {
    pub file: PathBuf,
    pub content_type: String,
    pub lasting: bool,
}

pub async fn guest_limit_reached(db: &PgPool) -> Result<bool, CoreError> {
    Ok(records::recent_guest_uploads(db).await? >= GUEST_UPLOADS_PER_HOUR)
}

pub(super) fn clean_orig_name(name: Option<&str>, extension: &str) -> String {
    let base = name.unwrap_or_default().rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned = base
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_ORIG_NAME_CHARS)
        .collect::<String>();

    if cleaned.trim().is_empty() {
        format!("bild.{extension}")
    } else {
        cleaned
    }
}

pub async fn upload(
    media_dir: &Path,
    bytes: &[u8],
    orig_name: Option<&str>,
    owner_id: Option<i64>,
    db: &PgPool,
) -> Result<String, UploadError> {
    let inspected = inspect(bytes)?;
    let filename = new_file_name(inspected.extension);

    if let Err(error) = store(media_dir, &filename, bytes).await {
        remove(media_dir, &filename).await;
        return Err(error.into());
    }

    let new = NewMedium {
        filename: &filename,
        orig_name: &clean_orig_name(orig_name, inspected.extension),
        content_type: inspected.content_type,
        owner_id,
    };

    let mut conn = db.acquire().await.map_err(CoreError::from)?;

    if let Err(error) = records::create(&new, &mut conn).await {
        remove(media_dir, &filename).await;
        return Err(error.into());
    }

    Ok(filename)
}

async fn exists(path: &Path) -> bool {
    tokio::fs::try_exists(path).await.unwrap_or(false)
}

async fn request_versions(medium_id: i64, db: &PgPool) {
    let enqueued = match db.acquire().await {
        Ok(mut conn) => ResizeImageJob::enqueue(medium_id, &mut conn).await,
        Err(error) => Err(error.into()),
    };

    if let Err(error) = enqueued {
        tracing::warn!(%error, medium_id, "could not enqueue image scaling");
    }
}

pub async fn delivery(
    media_dir: &Path,
    filename: &str,
    size: Option<&str>,
    db: &PgPool,
) -> Result<Option<Served>, CoreError> {
    let Some(row) = records::delivery(filename, db).await? else {
        return Ok(None);
    };

    if !is_delivered(&row.content_type) {
        return Ok(None);
    }

    let Some(original) = path(media_dir, filename, None) else {
        return Ok(None);
    };

    let version = size.and_then(Version::parse).filter(|_| is_scalable(&row.content_type));
    let scaled = version.and_then(|version| path(media_dir, filename, Some(version)));

    let (file, lasting) = match scaled {
        Some(scaled) if exists(&scaled).await => (scaled, true),

        Some(_) if exists(&original).await => {
            request_versions(row.medium_id, db).await;
            (original, false)
        }

        Some(_) => return Ok(None),
        None => (original, true),
    };

    Ok(Some(Served {
        file,
        content_type: row.content_type,
        lasting,
    }))
}
