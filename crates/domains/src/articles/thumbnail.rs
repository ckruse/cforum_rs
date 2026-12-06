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

use crate::media::{self, MediaError};
use crate::settings::Options;

#[cfg(test)]
mod tests;

const NOT_AN_IMAGE: &str = "Das ist kein Bild im Format PNG, JPEG, GIF oder WebP.";

pub(super) fn check(bytes: &[u8], settings: &Options) -> Result<&'static str, String> {
    if bytes.len() as i64 > media::max_upload_bytes(settings) {
        return Err(format!("Das Bild darf höchstens {} MB groß sein.", media::max_filesize_mb(settings)));
    }

    match media::inspect(bytes) {
        Ok(inspected) if media::is_scalable(inspected.content_type) => Ok(inspected.extension),
        Ok(_) | Err(MediaError::NotAnImage) => Err(NOT_AN_IMAGE.to_owned()),
        Err(error @ MediaError::TooLarge) => Err(error.to_string()),
    }
}

pub(crate) fn path(thumbnail_dir: &Path, message_id: i64, file_name: &str) -> Option<PathBuf> {
    if file_name.is_empty() || file_name.starts_with('.') || file_name.contains(['/', '\\']) {
        return None;
    }

    Some(thumbnail_dir.join(message_id.to_string()).join(file_name))
}

pub(super) struct Thumbnail<'a> {
    pub file_name: String,
    bytes: &'a [u8],
}

pub(super) fn prepare<'a>(bytes: &'a [u8], settings: &Options) -> Result<Thumbnail<'a>, CoreError> {
    let extension = check(bytes, settings).map_err(CoreError::General)?;

    Ok(Thumbnail {
        file_name: media::new_file_name(extension),
        bytes,
    })
}

impl Thumbnail<'_> {
    pub async fn store(&self, thumbnail_dir: &Path, message_id: i64) -> Result<(), CoreError> {
        let target = path(thumbnail_dir, message_id, &self.file_name)
            .ok_or_else(|| CoreError::General("invalid thumbnail path".to_owned()))?;

        if let Err(error) = write_file(&target, self.bytes).await {
            remove(thumbnail_dir, message_id, &self.file_name).await;
            return Err(CoreError::General(error.to_string()));
        }

        Ok(())
    }
}

async fn write_file(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = target.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }

    tokio::fs::write(target, bytes).await
}

pub(super) async fn remove(thumbnail_dir: &Path, message_id: i64, file_name: &str) {
    let Some(target) = path(thumbnail_dir, message_id, file_name) else {
        return;
    };

    if let Err(error) = tokio::fs::remove_file(&target).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, path = %target.display(), "could not remove thumbnail");
    }
}
