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

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use cf_domains::AppState;
use cf_domains::settings::Options;
use sha2::{Digest, Sha256};

#[cfg(test)]
mod tests;

const MAP_TILES: &str = "https://tile.openstreetmap.de";
const MAP_GEOCODER: &str = "https://nominatim.openstreetmap.org";

#[derive(Debug, Clone, Copy)]
pub struct Geocoder;

#[derive(Debug, Clone, Copy)]
pub struct ExternalFormAction;

#[derive(Debug, Clone)]
pub struct OwnAssets {
    script: Vec<String>,
    style: Vec<String>,
}

impl OwnAssets {
    pub fn from_settings(settings: &Options) -> Option<Self> {
        let script = own_sources(settings.own_js_file.as_deref(), settings.own_js.as_deref());
        let style = own_sources(settings.own_css_file.as_deref(), settings.own_css.as_deref());

        if script.is_empty() && style.is_empty() {
            return None;
        }

        Some(Self { script, style })
    }
}

pub fn policy(state: &AppState, own: Option<&OwnAssets>, geocoder: bool, external_forms: bool) -> String {
    let config = &state.config;
    let forum = config.origin();

    let base = vec!["'self'".to_owned(), forum.to_owned()];

    let mut script = admin_sources(state, |options| options.js_ressource.as_deref());
    let mut style = admin_sources(state, |options| options.css_ressource.as_deref());

    if let Some(own) = own {
        script.extend(own.script.iter().cloned());
        style.extend(own.style.iter().cloned());
    }

    let mut img = vec!["data:".to_owned(), MAP_TILES.to_owned()];
    img.extend(config.csp_img_sources.iter().cloned());
    img.extend(
        state
            .forums()
            .iter()
            .filter_map(|forum| forum.host.as_deref())
            .map(|host| config.origin_for_host(host)),
    );

    let mut connect: Vec<String> = websocket(forum).into_iter().collect();

    if geocoder {
        connect.push(MAP_GEOCODER.to_owned());
    }

    let form_action = if external_forms {
        vec!["https:".to_owned()]
    } else {
        Vec::new()
    };

    [
        "default-src 'self'".to_owned(),
        directive("script-src", &base, script),
        directive("style-src", &base, style),
        "style-src-attr 'unsafe-inline'".to_owned(),
        directive("img-src", &base, img),
        directive("font-src", &base, Vec::new()),
        directive("connect-src", &base, connect),
        directive("form-action", &base, form_action),
        directive("worker-src", &base, Vec::new()),
        directive("manifest-src", &base, Vec::new()),
        "object-src 'none'".to_owned(),
        "base-uri 'none'".to_owned(),
        "frame-ancestors 'none'".to_owned(),
    ]
    .join("; ")
}

fn directive(name: &str, base: &[String], extra: Vec<String>) -> String {
    let mut sources = base.iter().cloned().chain(extra).collect::<Vec<_>>();
    sources.sort();
    sources.dedup();

    format!("{name} {}", sources.join(" "))
}

fn admin_sources(state: &AppState, select: fn(&Options) -> Option<&str>) -> Vec<String> {
    let forums = state.forums();

    std::iter::once(None)
        .chain(forums.iter().map(|forum| Some(forum.forum_id)))
        .filter_map(|forum_id| select(&state.settings(forum_id)).and_then(origin))
        .collect()
}

fn own_sources(file: Option<&str>, inline: Option<&str>) -> Vec<String> {
    let mut sources = Vec::new();

    if let Some(origin) = file.and_then(origin) {
        sources.push(origin);
    }

    if let Some(inline) = inline {
        sources.push(hash(inline));
    }

    sources
}

fn origin(url: &str) -> Option<String> {
    let origin = url::Url::parse(url.trim()).ok()?.origin();

    if origin.is_tuple() {
        Some(origin.ascii_serialization())
    } else {
        None
    }
}

fn websocket(origin: &str) -> Option<String> {
    if let Some(host) = origin.strip_prefix("https://") {
        Some(format!("wss://{host}"))
    } else {
        origin.strip_prefix("http://").map(|host| format!("ws://{host}"))
    }
}

fn hash(source: &str) -> String {
    format!("'sha256-{}'", STANDARD.encode(Sha256::digest(source.as_bytes())))
}
