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
use axum::http::{Response, StatusCode, header};
use cf_domains::accounts::User;
use cf_domains::badges::BadgeType;
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_domains::messages::Message;
use cf_fixtures::{
    BadgeBuilder, BadgeUserBuilder, ForumBuilder, MessageBuilder, MessageVersionBuilder, ThreadBuilder, UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const SLUG: &str = "/2024/nov/24/versionen";

struct Setup {
    forum: Forum,
    message: Message,
    version_id: i64,
}

async fn setup(pool: &PgPool) -> Setup {
    let forum = ForumBuilder::new()
        .slug("self")
        .standard_permission(PermissionType::Write)
        .create(pool)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).slug(SLUG).create(pool).await;
    let message = MessageBuilder::new().thread(&thread).create(pool).await;
    let version_id = MessageVersionBuilder::new()
        .message(&message)
        .create(pool)
        .await
        .message_version_id;

    Setup {
        forum,
        message,
        version_id,
    }
}

async fn moderator(pool: &PgPool) -> User {
    let user = UserBuilder::new().username("Moderator").create(pool).await;
    let badge = BadgeBuilder::new()
        .badge_type(BadgeType::ModeratorTools)
        .create(pool)
        .await;
    BadgeUserBuilder::new().user(&user).badge(&badge).create(pool).await;

    user
}

async fn delete(app: &App, setup: &Setup, user: &User, version_id: i64) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;
    let path = format!("/{}{SLUG}/{}/versions/{version_id}/delete", setup.forum.slug, setup.message.message_id);

    cf_fixtures::post(&path)
        .form(&[])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn version_exists(pool: &PgPool, version_id: i64) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM message_versions WHERE message_version_id = $1)")
        .bind(version_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderators_may_not_delete_versions(pool: PgPool) {
    let setup = setup(&pool).await;
    let moderator = moderator(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = delete(&app, &setup, &moderator, setup.version_id).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert!(version_exists(&pool, setup.version_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admins_delete_versions(pool: PgPool) {
    let setup = setup(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = delete(&app, &setup, &admin, setup.version_id).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert!(
        response.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .ends_with(&format!("{SLUG}/{}/versions", setup.message.message_id))
    );
    assert!(!version_exists(&pool, setup.version_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn versions_of_other_messages_are_not_found(pool: PgPool) {
    let setup = setup(&pool).await;
    let other_thread = ThreadBuilder::new().forum(&setup.forum).create(&pool).await;
    let other = MessageBuilder::new().thread(&other_thread).create(&pool).await;
    let foreign_version = MessageVersionBuilder::new()
        .message(&other)
        .create(&pool)
        .await
        .message_version_id;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = delete(&app, &setup, &admin, foreign_version).await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
    assert!(version_exists(&pool, foreign_version).await);
}
