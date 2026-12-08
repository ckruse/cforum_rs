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

use std::sync::Arc;

use axum::middleware::from_fn_with_state;
use axum::{Json, Router};
use cf_domains::forums::{Forum, ForumType};
use cf_fixtures::ForumBuilder;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use sqlx::PgPool;

use super::*;

const FORUM_HOST: &str = "localhost:4001";
const BLOG_HOST: &str = "blog.localhost:4001";
const OTHER_BLOG_HOST: &str = "weblog.localhost:4001";

async fn echo(request: Request) -> Json<Value> {
    Json(json!({
        "uri": request.uri().to_string(),
        "forum": request.extensions().get::<Arc<Forum>>().map(|forum| forum.slug.clone()),
        "original_path": request.extensions().get::<OriginalPath>().map(|OriginalPath(path)| path.clone()),
        "host_forum": request.extensions().get::<HostForum>().map(|HostForum(forum)| forum.slug.clone()),
    }))
}

async fn rewrite(state: &AppState, host: &str, uri: &str) -> Value {
    let router = Router::new()
        .fallback(echo)
        .layer(from_fn_with_state(state.clone(), forum_slug))
        .layer(from_fn_with_state(state.clone(), host_forum));

    let response = cf_fixtures::get(uri).header(header::HOST, host).send(&router).await;
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();

    serde_json::from_slice(&body).unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn rewrites_forum_slug_to_all(pool: PgPool) {
    ForumBuilder::new().slug("self").create(&pool).await;
    let state = cf_fixtures::app_state(pool).await;

    let cases = [
        ("/self/2026/thread?page=2", "/all/2026/thread?page=2", "/self/2026/thread"),
        ("/self", "/all", "/self"),
        ("//self/2026/thread", "/all/2026/thread", "//self/2026/thread"),
    ];

    for (uri, rewritten, original_path) in cases {
        assert_eq!(
            json!({ "uri": rewritten, "forum": "self", "original_path": original_path, "host_forum": null }),
            rewrite(&state, FORUM_HOST, uri).await,
            "{uri}"
        );
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn leaves_other_paths_alone(pool: PgPool) {
    ForumBuilder::new().slug("self").create(&pool).await;
    let state = cf_fixtures::app_state(pool).await;

    for uri in ["/login", "/", "/selfish/x"] {
        assert_eq!(
            json!({ "uri": uri, "forum": null, "original_path": uri, "host_forum": null }),
            rewrite(&state, FORUM_HOST, uri).await,
            "{uri}"
        );
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn host_maps_to_forum_with_that_host(pool: PgPool) {
    let without_blog = cf_fixtures::app_state(pool.clone()).await;
    assert_eq!(
        json!({ "uri": "/2026/post", "forum": null, "original_path": "/2026/post", "host_forum": null }),
        rewrite(&without_blog, BLOG_HOST, "/2026/post").await
    );

    ForumBuilder::new()
        .slug("blog")
        .forum_type(ForumType::Blog)
        .host(BLOG_HOST)
        .create(&pool)
        .await;
    ForumBuilder::new()
        .slug("other-blog")
        .forum_type(ForumType::Blog)
        .host(OTHER_BLOG_HOST)
        .create(&pool)
        .await;
    let state = cf_fixtures::app_state(pool).await;

    let cases = [
        (
            BLOG_HOST,
            "/2026/post",
            json!({ "uri": "/__blog/2026/post", "forum": "blog", "original_path": "/2026/post", "host_forum": "blog" }),
        ),
        (
            "BLOG.localhost:4001",
            "/",
            json!({ "uri": "/__blog", "forum": "blog", "original_path": "/", "host_forum": "blog" }),
        ),
        (
            OTHER_BLOG_HOST,
            "/feed/rss",
            json!({ "uri": "/__blog/feed/rss", "forum": "other-blog", "original_path": "/feed/rss", "host_forum": "other-blog" }),
        ),
        (BLOG_HOST, "/ws", json!({ "uri": "/ws", "forum": "blog", "original_path": "/ws", "host_forum": "blog" })),
        (
            BLOG_HOST,
            "/images/x.png",
            json!({ "uri": "/images/x.png", "forum": "blog", "original_path": "/images/x.png", "host_forum": "blog" }),
        ),
        (
            FORUM_HOST,
            "/2026/post",
            json!({ "uri": "/2026/post", "forum": null, "original_path": "/2026/post", "host_forum": null }),
        ),
        (
            FORUM_HOST,
            "/blog/2026/post",
            json!({ "uri": "/all/2026/post", "forum": "blog", "original_path": "/blog/2026/post", "host_forum": null }),
        ),
    ];

    for (host, uri, expected) in cases {
        assert_eq!(expected, rewrite(&state, host, uri).await, "{host}{uri}");
    }
}

async fn rewrite_legacy(uri: &str) -> String {
    let router = Router::new().fallback(echo).layer(axum::middleware::from_fn(legacy));

    let response = cf_fixtures::get(uri)
        .header(header::HOST, FORUM_HOST)
        .send(&router)
        .await;
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: Value = serde_json::from_slice(&body).unwrap();

    value["uri"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn rewrites_message_shortcut() {
    assert_eq!("/__rewrite/m/123", rewrite_legacy("/m123").await);

    for uri in ["/m12x", "/mail", "/m", "/m+12", "/m123/foo"] {
        assert_eq!(uri, rewrite_legacy(uri).await, "{uri}");
    }
}

#[tokio::test]
async fn rewrites_old_thread_and_message_ids() {
    for uri in ["/?t=1&m=2", "/my/?t=1&m=2", "/my?t=1&m=2", "/?m=2&t=1&foo=bar"] {
        assert!(rewrite_legacy(uri).await.starts_with("/__rewrite/t/1/m/2?"), "{uri}");
    }

    for uri in ["/?t=1", "/?t=a&m=2", "/login?t=1&m=2", "/self/?t=1&m=2"] {
        assert_eq!(uri, rewrite_legacy(uri).await, "{uri}");
    }
}
