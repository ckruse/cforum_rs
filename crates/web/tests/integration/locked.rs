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

use axum::body::Body;
use axum::http::{Response, StatusCode};
use cf_domains::accounts::User;
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_fixtures::{ForumBuilder, MessageBuilder, OptionsBuilder, SettingsBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const NOTICE: &str = "cf-lock-notice";

async fn public_forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(PermissionType::Read)
        .create(pool)
        .await
}

async fn lock(pool: &PgPool, forum: Option<&Forum>) {
    let mut settings = SettingsBuilder::new().options(OptionsBuilder::new().locked(Some(true)).build());

    if let Some(forum) = forum {
        settings = settings.forum_id(forum.forum_id);
    }

    settings.create(pool).await;
}

async fn get(app: &App, path: &str, user: Option<&User>) -> Response<Body> {
    let mut request = cf_fixtures::get(path);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    request.send(&app.router).await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn global_lock_blocks_everyone_but_admins(pool: PgPool) {
    public_forum(&pool, "one").await;
    let admin = UserBuilder::new().username("Chefin").admin(true).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    lock(&pool, None).await;
    let app = App::new(pool).await;

    assert_eq!(StatusCode::SERVICE_UNAVAILABLE, get(&app, "/", None).await.status());
    assert_eq!(StatusCode::SERVICE_UNAVAILABLE, get(&app, "/one", Some(&user)).await.status());
    assert_eq!(StatusCode::OK, get(&app, "/login", None).await.status());

    let response = get(&app, "/", Some(&admin)).await;
    assert_eq!(StatusCode::OK, response.status());
    assert!(super::body_text(response).await.contains(NOTICE));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_lock_blocks_only_that_forum(pool: PgPool) {
    let locked = public_forum(&pool, "locked").await;
    let open = public_forum(&pool, "open").await;
    ThreadBuilder::new()
        .forum(&locked)
        .message(MessageBuilder::new().subject("Gesperrter Thread"))
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&open)
        .message(MessageBuilder::new().subject("Offener Thread"))
        .create(&pool)
        .await;
    let admin = UserBuilder::new().username("Chefin").admin(true).create(&pool).await;
    lock(&pool, Some(&locked)).await;
    let app = App::new(pool).await;

    assert_eq!(StatusCode::SERVICE_UNAVAILABLE, get(&app, "/locked", None).await.status());

    let response = get(&app, "/all", None).await;
    assert_eq!(StatusCode::OK, response.status());
    let body = super::body_text(response).await;
    assert!(body.contains("Offener Thread"));
    assert!(!body.contains("Gesperrter Thread"));
    assert!(!body.contains(NOTICE));

    let response = get(&app, "/locked", Some(&admin)).await;
    assert_eq!(StatusCode::OK, response.status());
    let body = super::body_text(response).await;
    assert!(body.contains("Gesperrter Thread"));
    assert!(body.contains(NOTICE));
}
