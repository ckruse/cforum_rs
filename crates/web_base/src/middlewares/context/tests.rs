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

use axum::http::header;
use axum::middleware::from_fn_with_state;
use axum::{Json, Router};
use cf_domains::accounts::User;
use cf_domains::forums::ForumType;
use cf_domains::groups::AccessLevel;
use cf_fixtures::{ForumBuilder, GroupBuilder, GroupUserBuilder, OptionsBuilder, PermissionBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower_sessions::cookie::time::{Duration, OffsetDateTime};
use tower_sessions::session::{Id, Record};
use tower_sessions::{SessionManagerLayer, SessionStore};

use super::*;
use crate::MokaStore;
use crate::middlewares::url_rewrite;

const FORUM_HOST: &str = "localhost:4001";
const BLOG_HOST: &str = "blog.localhost:4001";

async fn echo(ctx: Ctx) -> Json<Value> {
    let mut visible: Vec<&str> = ctx.visible_forums.iter().map(|forum| forum.slug.as_str()).collect();
    visible.sort_unstable();

    Json(json!({
        "visible_forums": visible,
        "flash": ctx.flash,
        "current_forum": ctx.current_forum.as_deref().map(|forum| forum.slug.as_str()),
        "original_path": ctx.original_path,
        "is_blog": ctx.is_blog,
    }))
}

async fn load_ctx(state: &AppState, store: &MokaStore, session: Option<Id>, host: &str, uri: &str) -> Value {
    let mut request = cf_fixtures::get(uri).header(header::HOST, host);

    if let Some(session) = session {
        request = request.cookie(format!("id={session}"));
    }

    send(state, store, request).await
}

async fn send(state: &AppState, store: &MokaStore, request: cf_fixtures::TestRequest) -> Value {
    let router = Router::new()
        .fallback(echo)
        .layer(from_fn_with_state(state.clone(), load))
        .layer(from_fn_with_state(state.clone(), url_rewrite::forum_slug))
        .layer(from_fn_with_state(state.clone(), url_rewrite::host_forum))
        .layer(SessionManagerLayer::new(store.clone()));

    let response = request.send(&router).await;
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();

    serde_json::from_slice(&body).unwrap()
}

async fn session(store: &MokaStore, data: HashMap<String, Value>) -> Id {
    let mut record = Record {
        id: Id::default(),
        data,
        expiry_date: OffsetDateTime::now_utc() + Duration::hours(1),
    };

    store.create(&mut record).await.unwrap();
    record.id
}

async fn logged_in(store: &MokaStore, user: &User) -> Id {
    session(
        store,
        HashMap::from([
            ("user_id".to_owned(), json!(user.user_id)),
            ("session_version".to_owned(), json!(user.session_version)),
        ]),
    )
    .await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn visible_forums_depend_on_user(pool: PgPool) {
    ForumBuilder::new()
        .slug("public")
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    ForumBuilder::new()
        .slug("known")
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    let private = ForumBuilder::new().slug("private").create(&pool).await;

    let user = UserBuilder::new().create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let granted = UserBuilder::new().create(&pool).await;
    let group = GroupBuilder::new().create(&pool).await;
    GroupUserBuilder::new().group(&group).user(&granted).create(&pool).await;
    PermissionBuilder::new()
        .group(&group)
        .forum(&private)
        .permission(AccessLevel::Read)
        .create(&pool)
        .await;

    let state = cf_fixtures::app_state(pool).await;
    let store = MokaStore::new(10);

    let cases = [
        ("anonymous", None, json!(["public"])),
        ("user", Some(logged_in(&store, &user).await), json!(["known", "public"])),
        ("granted", Some(logged_in(&store, &granted).await), json!(["known", "private", "public"])),
        ("admin", Some(logged_in(&store, &admin).await), json!(["known", "private", "public"])),
    ];

    for (case, session, expected) in cases {
        let ctx = load_ctx(&state, &store, session, FORUM_HOST, "/").await;
        assert_eq!(expected, ctx["visible_forums"], "{case}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn flash_is_shown_once(pool: PgPool) {
    let state = cf_fixtures::app_state(pool).await;
    let store = MokaStore::new(10);
    let id = session(&store, HashMap::from([("flash".to_owned(), json!("hello"))])).await;

    assert_eq!(json!("hello"), load_ctx(&state, &store, Some(id), FORUM_HOST, "/").await["flash"]);

    let record = store.load(&id).await.unwrap().unwrap();
    assert!(!record.data.contains_key("flash"));

    assert_eq!(Value::Null, load_ctx(&state, &store, Some(id), FORUM_HOST, "/").await["flash"]);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn background_requests_keep_the_flash(pool: PgPool) {
    let state = cf_fixtures::app_state(pool).await;
    let store = MokaStore::new(10);
    let id = session(&store, HashMap::from([("flash".to_owned(), json!("hello"))])).await;

    let request = cf_fixtures::get("/")
        .header(header::HOST, FORUM_HOST)
        .header(BACKGROUND_HEADER, "1")
        .cookie(format!("id={id}"));

    assert_eq!(Value::Null, send(&state, &store, request).await["flash"]);
    assert_eq!(json!("hello"), load_ctx(&state, &store, Some(id), FORUM_HOST, "/").await["flash"]);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn context_describes_request(pool: PgPool) {
    ForumBuilder::new()
        .slug("self")
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    ForumBuilder::new()
        .slug("blog")
        .forum_type(ForumType::Blog)
        .host(BLOG_HOST)
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    let state = cf_fixtures::app_state(pool).await;
    let store = MokaStore::new(10);

    let cases = [
        (FORUM_HOST, "/self/x", json!("self"), "/self/x", false),
        (BLOG_HOST, "/post", json!("blog"), "/post", true),
    ];

    for (host, uri, current_forum, original_path, is_blog) in cases {
        let ctx = load_ctx(&state, &store, None, host, uri).await;

        assert_eq!(current_forum, ctx["current_forum"], "{host}{uri}");
        assert_eq!(json!(original_path), ctx["original_path"], "{host}{uri}");
        assert_eq!(json!(is_blog), ctx["is_blog"], "{host}{uri}");
    }
}

#[test]
fn motds_lists_global_and_forum_once() {
    let global = OptionsBuilder::new().motd(Some("global".to_owned())).build();
    let forum = OptionsBuilder::new().motd(Some("forum".to_owned())).build();

    assert_eq!(motds(&global, &forum), vec!["global".to_owned(), "forum".to_owned()]);
    assert_eq!(motds(&global, &global.clone()), vec!["global".to_owned()]);
}
