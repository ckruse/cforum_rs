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

use axum::http::{StatusCode, header};
use cf_core::config::Config;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

fn config() -> Config {
    let dir = std::env::temp_dir().join(format!("cf-web-assets-{}", std::process::id()));

    for sub in ["images", "css", "media"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
        std::fs::write(dir.join(sub).join("a.svg"), "<svg/>").unwrap();
    }

    std::fs::create_dir_all(dir.join("js")).unwrap();
    std::fs::write(dir.join("css").join("a.css"), "a::after{content:\"▾\"}").unwrap();
    std::fs::write(dir.join("js").join("a.js"), "console.log(\"▾\");").unwrap();

    Config {
        static_dir: dir,
        ..cf_fixtures::config()
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn static_assets_are_cached_by_version(pool: PgPool) {
    let config = config();
    let version = cf_domains::paths::asset_version(&config, "images/a.svg").unwrap();
    let app = App::with_config(pool, config).await;

    let current = format!("/assets/images/a.svg?v={version}");
    let cases = [
        (current.as_str(), "public, max-age=31536000, immutable"),
        ("/assets/images/a.svg?v=stale", "no-cache"),
        ("/assets/images/a.svg", "no-cache"),
        ("/assets/css/a.svg", "public, max-age=31536000, immutable"),
        ("/assets/media/a.svg", "public, max-age=31536000, immutable"),
    ];

    for (path, cache_control) in cases {
        let response = cf_fixtures::get(path).send(&app.router).await;

        assert_eq!(StatusCode::OK, response.status(), "{path}");
        assert_eq!(
            Some(cache_control),
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            "{path}"
        );
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn textual_assets_declare_utf8(pool: PgPool) {
    let app = App::with_config(pool, config()).await;

    let cases = [
        ("/assets/css/a.css", "text/css; charset=utf-8"),
        ("/assets/js/a.js", "text/javascript; charset=utf-8"),
        ("/assets/images/a.svg", "image/svg+xml"),
    ];

    for (path, content_type) in cases {
        let response = cf_fixtures::get(path).send(&app.router).await;

        assert_eq!(StatusCode::OK, response.status(), "{path}");
        assert_eq!(
            Some(content_type),
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            "{path}"
        );
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn missing_static_assets_are_not_cached(pool: PgPool) {
    let app = App::with_config(pool, config()).await;

    for path in [
        "/assets/images/missing.svg?v=abc",
        "/assets/css/missing.css",
        "/uploads/missing.png",
    ] {
        let response = cf_fixtures::get(path).send(&app.router).await;

        assert_eq!(StatusCode::NOT_FOUND, response.status(), "{path}");
        assert_eq!(None, response.headers().get(header::CACHE_CONTROL), "{path}");
    }
}
