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

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use zip::CompressionMethod;
use zip::result::ZipError;
use zip::write::{SimpleFileOptions, ZipWriter};

use super::data::{ExportFile, Section};

#[derive(Debug, thiserror::Error)]
pub(super) enum ArchiveError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("zip error: {0}")]
    Zip(#[from] ZipError),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

pub(super) fn write(target: &Path, sections: &[Section], files: &[ExportFile]) -> Result<(), ArchiveError> {
    let result = write_archive(target, sections, files);

    if result.is_err() {
        let _ = std::fs::remove_file(target);
    }

    result
}

fn write_archive(target: &Path, sections: &[Section], files: &[ExportFile]) -> Result<(), ArchiveError> {
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }

    let mut zip = ZipWriter::new(BufWriter::new(File::create(target)?));
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

    for section in sections {
        zip.start_file(section.name, deflated)?;
        serde_json::to_writer_pretty(&mut zip, &section.data)?;
    }

    for file in files {
        let mut source = match File::open(&file.source) {
            Ok(source) => source,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };

        zip.start_file(file.archive_path.as_str(), stored)?;
        std::io::copy(&mut source, &mut zip)?;
    }

    zip.finish()?.flush()?;

    Ok(())
}
