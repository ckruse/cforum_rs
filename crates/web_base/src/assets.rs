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
    #[allow(unused_variables)]
    let manifest = load(config)?;

    #[cfg(not(debug_assertions))]
    let _ = LOADED.set(manifest);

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
