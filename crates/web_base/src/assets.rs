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
use std::fs;
use std::path::PathBuf;
#[cfg(not(debug_assertions))]
use std::sync::OnceLock;

use cf_core::config::Config;
use serde::Deserialize;

const MANIFEST: &str = "js/manifest.json";

#[derive(thiserror::Error, Debug)]
pub enum AssetError {
    #[error("could not read {0} (run `just assets`): {1}")]
    Read(PathBuf, std::io::Error),

    #[error("could not parse {0}: {1}")]
    Parse(PathBuf, serde_json::Error),

    #[error("{0} has no entry {1:?}")]
    MissingEntry(PathBuf, &'static str),

    #[error("could not read static assets in {0}: {1}")]
    Versions(PathBuf, std::io::Error),
}

#[derive(Deserialize)]
struct Chunk {
    file: String,
}

type Manifest = HashMap<String, Chunk>;

const ENTRIES: &[&str] = &["css/app.css", "js/app.ts"];

#[cfg(not(debug_assertions))]
static LOADED: OnceLock<Manifest> = OnceLock::new();

fn load(config: &Config) -> Result<Manifest, AssetError> {
    let path = config.static_dir.join(MANIFEST);
    let json = fs::read_to_string(&path).map_err(|err| AssetError::Read(path.clone(), err))?;
    let manifest: Manifest = serde_json::from_str(&json).map_err(|err| AssetError::Parse(path.clone(), err))?;

    if let Some(entry) = ENTRIES.iter().find(|entry| !manifest.contains_key(**entry)) {
        return Err(AssetError::MissingEntry(path, entry));
    }

    Ok(manifest)
}

pub fn check(config: &Config) -> Result<(), AssetError> {
    #[cfg(debug_assertions)]
    load(config)?;

    #[cfg(not(debug_assertions))]
    let _ = LOADED.set(load(config)?);

    cf_domains::paths::load_asset_versions(config)
        .map_err(|err| AssetError::Versions(config.static_dir.clone(), err))?;

    Ok(())
}

pub fn path(config: &Config, entry: &str) -> String {
    #[cfg(not(debug_assertions))]
    let file = LOADED
        .get()
        .and_then(|manifest| manifest.get(entry))
        .map(|chunk| chunk.file.clone());

    #[cfg(debug_assertions)]
    let file = match load(config) {
        Ok(manifest) => manifest.get(entry).map(|chunk| chunk.file.clone()),
        Err(error) => {
            tracing::warn!(%error, "could not load asset manifest");
            None
        }
    };

    #[cfg(not(debug_assertions))]
    let _ = config;

    file.unwrap_or_else(|| {
        tracing::error!(entry, "asset not found in manifest");
        entry.to_owned()
    })
}

pub fn service_worker_url(config: &Config) -> String {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("css", &cf_domains::paths::asset_url(config, path(config, "css/app.css")))
        .append_pair("v", &path(config, "js/app.ts"))
        .finish();

    format!("/sw.js?{query}")
}
