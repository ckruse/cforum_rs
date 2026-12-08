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

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::assets;
use crate::middlewares::context::Ctx;

const MANIFEST_CACHE: &str = "public, max-age=3600";
const OFFLINE_CACHE: &str = "no-cache";

#[derive(Template, WebTemplate)]
#[template(path = "offline.html.j2")]
pub struct OfflineTpl {
    stylesheet: String,
}

#[debug_handler]
pub async fn manifest(ctx: Ctx) -> Response {
    let manifest = json!({
        "id": "/",
        "name": "SELFHTML Forum",
        "short_name": "SELFHTML",
        "description": "Das SELFHTML-Forum als Ergänzung zu Wiki und Weblog",
        "lang": "de",
        "start_url": "/",
        "scope": "/",
        "display": "standalone",
        "theme_color": "#2d6886",
        "background_color": "#ffffff",
        "icons": [
            { "src": cf_domains::paths::asset_url(&ctx.config, "images/icon-192.png"), "sizes": "192x192", "type": "image/png" },
            { "src": cf_domains::paths::asset_url(&ctx.config, "images/icon-512.png"), "sizes": "512x512", "type": "image/png" },
            { "src": cf_domains::paths::asset_url(&ctx.config, "images/icon-maskable-512.png"), "sizes": "512x512", "type": "image/png", "purpose": "maskable" },
        ],
        "launch_handler": { "client_mode": ["navigate-existing", "auto"] },
        "shortcuts": [
            { "name": "Neuer Thread", "url": "/all/new", "icons": shortcut_icons(&ctx, "shortcut-new-thread") },
            { "name": "Benachrichtigungen", "url": "/notifications", "icons": shortcut_icons(&ctx, "shortcut-notifications") },
            { "name": "Private Nachrichten", "url": "/mails", "icons": shortcut_icons(&ctx, "shortcut-mails") },
        ],
        "screenshots": [
            { "src": cf_domains::paths::asset_url(&ctx.config, "images/screenshot-wide.png"), "sizes": "1280x800", "type": "image/png", "form_factor": "wide", "label": "Thread-Ansicht auf dem Desktop" },
            { "src": cf_domains::paths::asset_url(&ctx.config, "images/screenshot-narrow.png"), "sizes": "750x1334", "type": "image/png", "form_factor": "narrow", "label": "Forenübersicht auf dem Smartphone" },
        ],
        "share_target": {
            "action": "/share",
            "method": "POST",
            "enctype": "multipart/form-data",
            "params": {
                "title": "title",
                "text": "text",
                "url": "url",
                "files": [{ "name": "image", "accept": ["image/png", "image/jpeg", "image/gif", "image/webp"] }],
            },
        },
    });

    (
        [
            (header::CONTENT_TYPE, "application/manifest+json"),
            (header::CACHE_CONTROL, MANIFEST_CACHE),
        ],
        manifest.to_string(),
    )
        .into_response()
}

fn shortcut_icons(ctx: &Ctx, name: &str) -> serde_json::Value {
    json!([
        { "src": cf_domains::paths::asset_url(&ctx.config, format!("images/{name}.svg")), "sizes": "any", "type": "image/svg+xml" },
        { "src": cf_domains::paths::asset_url(&ctx.config, format!("images/{name}-96.png")), "sizes": "96x96", "type": "image/png" },
    ])
}

#[debug_handler]
pub async fn offline(ctx: Ctx) -> Response {
    let stylesheet = cf_domains::paths::asset_url(&ctx.config, assets::path(&ctx.config, "css/app.css"));

    ([(header::CACHE_CONTROL, OFFLINE_CACHE)], OfflineTpl { stylesheet }).into_response()
}
