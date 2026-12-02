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
use std::path::Path;
#[cfg(not(debug_assertions))]
use std::sync::OnceLock;
use std::{fs, io};

use cf_core::config::Config;
use sha2::{Digest, Sha256};

const VERSION_BYTES: usize = 5;
const BUNDLE_DIRS: [&str; 3] = ["css", "js", "media"];

type Versions = HashMap<String, String>;

#[cfg(not(debug_assertions))]
static VERSIONS: OnceLock<Versions> = OnceLock::new();

pub(super) fn hash(path: &Path) -> Option<String> {
    let body = fs::read(path).ok()?;
    let digest = Sha256::digest(&body);

    Some(digest[..VERSION_BYTES].iter().map(|b| format!("{b:02x}")).collect())
}

fn collect(root: &Path, dir: &Path, versions: &mut Versions) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;

        if file_type.is_dir() {
            let bundle = dir == root && BUNDLE_DIRS.iter().any(|name| entry.file_name() == *name);

            if !bundle {
                collect(root, &path, versions)?;
            }
        } else if file_type.is_file() {
            let relative = path.strip_prefix(root).ok().and_then(Path::to_str);

            if let (Some(relative), Some(version)) = (relative, hash(&path)) {
                versions.insert(relative.to_owned(), version);
            }
        }
    }

    Ok(())
}

pub(super) fn scan(root: &Path) -> io::Result<Versions> {
    let mut versions = Versions::new();
    collect(root, root, &mut versions)?;

    Ok(versions)
}

pub fn load_asset_versions(config: &Config) -> io::Result<()> {
    let versions = scan(&config.static_dir)?;

    #[cfg(not(debug_assertions))]
    let _ = VERSIONS.set(versions);

    #[cfg(debug_assertions)]
    let _ = versions;

    Ok(())
}

pub fn asset_version(config: &Config, file: &str) -> Option<String> {
    if file.split('/').any(|segment| segment == "..") {
        return None;
    }

    if file.split_once('/').is_some_and(|(dir, _)| BUNDLE_DIRS.contains(&dir)) {
        return None;
    }

    #[cfg(not(debug_assertions))]
    let version = VERSIONS.get().and_then(|versions| versions.get(file)).cloned();

    #[cfg(not(debug_assertions))]
    let _ = config;

    #[cfg(debug_assertions)]
    let version = hash(&config.static_dir.join(file));

    version
}
