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

use std::io::Cursor;
use std::path::{Path, PathBuf};

use cf_core::CoreError;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};
use sqlx::PgExecutor;

use crate::effects::Effects;
use crate::media::{self, MediaError};
use crate::paths::id_partition;

#[cfg(test)]
mod tests;

const STYLES: [&str; 3] = ["original", "medium", "thumb"];
const ORIGINAL_MAX: u32 = 1024;
const MEDIUM_SIZE: u32 = 100;
const THUMB_SIZE: u32 = 20;

#[derive(Debug, thiserror::Error)]
pub enum AvatarError {
    #[error("Das ist kein Bild im Format PNG, JPEG, GIF oder WebP.")]
    NotAnImage,
    #[error(transparent)]
    Invalid(#[from] MediaError),
    #[error(transparent)]
    Failed(#[from] CoreError),
}

impl From<std::io::Error> for AvatarError {
    fn from(error: std::io::Error) -> Self {
        Self::Failed(CoreError::General(error.to_string()))
    }
}

pub(crate) fn avatar_path(avatar_dir: &Path, user_id: i64, style: &str, file_name: &str) -> Option<PathBuf> {
    if file_name.is_empty() || file_name.starts_with('.') || file_name.contains(['/', '\\']) {
        return None;
    }

    Some(avatar_dir.join(id_partition(user_id)).join(style).join(file_name))
}

fn render(bytes: &[u8]) -> Result<[Vec<u8>; 3], AvatarError> {
    let image = media::decode(bytes).map_err(|_| AvatarError::NotAnImage)?;

    let original = if image.width() > ORIGINAL_MAX || image.height() > ORIGINAL_MAX {
        image.resize(ORIGINAL_MAX, ORIGINAL_MAX, FilterType::Lanczos3)
    } else {
        image.clone()
    };

    let medium = image.resize_to_fill(MEDIUM_SIZE, MEDIUM_SIZE, FilterType::Lanczos3);
    let thumb = image.resize_to_fill(THUMB_SIZE, THUMB_SIZE, FilterType::Lanczos3);

    Ok([encode_png(&original)?, encode_png(&medium)?, encode_png(&thumb)?])
}

fn encode_png(image: &DynamicImage) -> Result<Vec<u8>, AvatarError> {
    let mut out = Cursor::new(Vec::new());

    image
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|error| CoreError::General(error.to_string()))?;

    Ok(out.into_inner())
}

async fn write_files(avatar_dir: &Path, user_id: i64, file_name: &str, versions: &[Vec<u8>; 3]) -> std::io::Result<()> {
    for (style, bytes) in STYLES.iter().zip(versions) {
        let target = avatar_path(avatar_dir, user_id, style, file_name).ok_or(std::io::ErrorKind::InvalidInput)?;

        if let Some(dir) = target.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }

        tokio::fs::write(target, bytes).await?;
    }

    Ok(())
}

pub async fn remove_avatar_files(avatar_dir: &Path, user_id: i64, file_name: &str) {
    for style in STYLES {
        let Some(target) = avatar_path(avatar_dir, user_id, style, file_name) else {
            return;
        };

        if let Err(error) = tokio::fs::remove_file(&target).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, path = %target.display(), "could not remove avatar");
        }
    }
}

pub async fn replace_avatar(
    avatar_dir: &Path,
    user_id: i64,
    bytes: Vec<u8>,
    db: impl PgExecutor<'_>,
) -> Result<Effects, AvatarError> {
    let inspected = media::inspect(&bytes)?;

    if !media::is_scalable(inspected.content_type) {
        return Err(AvatarError::NotAnImage);
    }

    let versions = tokio::task::spawn_blocking(move || render(&bytes))
        .await
        .map_err(|error| CoreError::General(error.to_string()))??;

    let file_name = format!("avatar-{}.png", uuid::Uuid::new_v4().simple());

    if let Err(error) = write_files(avatar_dir, user_id, &file_name, &versions).await {
        remove_avatar_files(avatar_dir, user_id, &file_name).await;
        return Err(error.into());
    }

    let file_size = i32::try_from(versions[0].len()).unwrap_or(i32::MAX);

    let result = sqlx::query_scalar!(
        r#"
        UPDATE users u
        SET
            avatar_file_name = $2,
            avatar_content_type = 'image/png',
            avatar_file_size = $3,
            avatar_updated_at = NOW() AT TIME ZONE 'utc',
            updated_at = NOW() AT TIME ZONE 'utc'
        FROM (SELECT avatar_file_name FROM users WHERE user_id = $1 FOR UPDATE) old
        WHERE u.user_id = $1
        RETURNING old.avatar_file_name
        "#,
        user_id,
        file_name,
        file_size
    )
    .fetch_optional(db)
    .await;

    let previous = match result {
        Ok(Some(previous)) => previous,
        Ok(None) => {
            remove_avatar_files(avatar_dir, user_id, &file_name).await;
            return Err(CoreError::General(format!("user #{user_id} not found")).into());
        }
        Err(error) => {
            remove_avatar_files(avatar_dir, user_id, &file_name).await;
            return Err(CoreError::from(error).into());
        }
    };

    if let Some(previous) = previous {
        remove_avatar_files(avatar_dir, user_id, &previous).await;
    }

    Ok(Effects::new().user_changed(user_id))
}

pub async fn delete_avatar(avatar_dir: &Path, user_id: i64, db: impl PgExecutor<'_>) -> Result<Effects, CoreError> {
    let previous = sqlx::query_scalar!(
        r#"
        UPDATE users u
        SET
            avatar_file_name = NULL,
            avatar_content_type = NULL,
            avatar_file_size = NULL,
            avatar_updated_at = NULL,
            updated_at = NOW() AT TIME ZONE 'utc'
        FROM (SELECT avatar_file_name FROM users WHERE user_id = $1 FOR UPDATE) old
        WHERE u.user_id = $1
        RETURNING old.avatar_file_name
        "#,
        user_id
    )
    .fetch_optional(db)
    .await?
    .flatten();

    if let Some(previous) = previous {
        remove_avatar_files(avatar_dir, user_id, &previous).await;
    }

    Ok(Effects::new().user_changed(user_id))
}
