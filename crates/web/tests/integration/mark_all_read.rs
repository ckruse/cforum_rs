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

use axum::http::StatusCode;
use cf_domains::accounts::User;
use cf_domains::forums::Forum;
use cf_domains::groups::AccessLevel;
use cf_domains::live::LiveEvent;
use cf_domains::notifications::ObjectType;
use cf_domains::threads::Thread;
use cf_fixtures::{ForumBuilder, NotificationBuilder, OptionsBuilder, SettingsBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;
use tokio::sync::broadcast;

use super::App;

async fn forum(pool: &PgPool, slug: &str, visible: bool) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .visible(visible)
        .create(pool)
        .await
}

async fn thread(pool: &PgPool, forum: &Forum) -> Thread {
    ThreadBuilder::new()
        .forum(forum)
        .slug(format!("/2023/nov/22/{}", forum.slug))
        .create(pool)
        .await
}

async fn read_ids(pool: &PgPool, user: &User) -> Vec<i64> {
    sqlx::query_scalar("SELECT message_id FROM read_messages WHERE user_id = $1 ORDER BY message_id")
        .bind(user.user_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn post(
    app: &App,
    path: &str,
    user: Option<&User>,
    form: &[(&str, &str)],
) -> axum::http::Response<axum::body::Body> {
    let mut request = cf_fixtures::post(path).form(form);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    request.send(&app.router).await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn marks_only_current_forum_and_redirects_back(pool: PgPool) {
    let html = forum(&pool, "html", true).await;
    let css = forum(&pool, "css", true).await;
    let user = UserBuilder::new().create(&pool).await;
    let html_thread = thread(&pool, &html).await;
    thread(&pool, &css).await;
    let app = App::new(pool.clone()).await;

    let return_to = "http://localhost:4001/html?p=2";
    let response = post(&app, "/html/mark-all-read", Some(&user), &[("return_to", return_to)]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(return_to), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Alle Beiträge wurden als gelesen markiert.")),
        super::flash(&app.store, &response).await
    );
    assert_eq!(vec![html_thread.message_id], read_ids(&pool, &user).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn all_forums_skips_unlisted_forums(pool: PgPool) {
    let listed = forum(&pool, "listed", true).await;
    let unlisted = forum(&pool, "unlisted", false).await;
    let user = UserBuilder::new().create(&pool).await;
    let listed_thread = thread(&pool, &listed).await;
    thread(&pool, &unlisted).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, "/all/mark-all-read", Some(&user), &[]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/all"), super::location(&response));
    assert_eq!(vec![listed_thread.message_id], read_ids(&pool, &user).await);
}

async fn notification_oids(pool: &PgPool, user: &User) -> Vec<i64> {
    sqlx::query_scalar("SELECT oid FROM notifications WHERE recipient_id = $1")
        .bind(user.user_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn notify(pool: &PgPool, user: &User, oid: i64) {
    NotificationBuilder::new()
        .recipient(user)
        .oid(oid)
        .otype(ObjectType::MessageAnswer)
        .create(pool)
        .await;
}

fn counts_changed_for(events: &mut broadcast::Receiver<Arc<LiveEvent>>, user: &User) -> usize {
    std::iter::from_fn(|| events.try_recv().ok())
        .filter(|event| matches!(&**event, LiveEvent::CountsChanged(ids) if ids.contains(&user.user_id)))
        .count()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deletes_notifications_of_messages_marked_read(pool: PgPool) {
    let html = forum(&pool, "html", true).await;
    let user = UserBuilder::new().create(&pool).await;
    let html_thread = thread(&pool, &html).await;
    notify(&pool, &user, html_thread.message_id).await;
    let app = App::new(pool.clone()).await;

    post(&app, "/html/mark-all-read", Some(&user), &[]).await;

    assert!(notification_oids(&pool, &user).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn keeps_notifications_when_deleting_is_disabled(pool: PgPool) {
    let html = forum(&pool, "html", true).await;
    let user = UserBuilder::new().create(&pool).await;
    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(OptionsBuilder::new().delete_read_notifications(Some(false)).build())
        .create(&pool)
        .await;
    let html_thread = thread(&pool, &html).await;
    notify(&pool, &user, html_thread.message_id).await;
    let app = App::new(pool.clone()).await;

    post(&app, "/html/mark-all-read", Some(&user), &[]).await;

    assert_eq!(vec![html_thread.message_id], notification_oids(&pool, &user).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn publishes_counts_changed_only_when_something_changed(pool: PgPool) {
    let html = forum(&pool, "html", true).await;
    let user = UserBuilder::new().create(&pool).await;
    let html_thread = thread(&pool, &html).await;
    let app = App::new(pool.clone()).await;
    let mut events = app.state.live.subscribe();

    post(&app, "/html/mark-all-read", Some(&user), &[]).await;
    assert_eq!(1, counts_changed_for(&mut events, &user));

    post(&app, "/html/mark-all-read", Some(&user), &[]).await;
    assert_eq!(0, counts_changed_for(&mut events, &user));

    notify(&pool, &user, html_thread.message_id).await;
    post(&app, "/html/mark-all-read", Some(&user), &[]).await;
    assert_eq!(1, counts_changed_for(&mut events, &user));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn requires_login(pool: PgPool) {
    let html = forum(&pool, "html", true).await;
    thread(&pool, &html).await;
    let app = App::new(pool).await;

    let response = post(&app, "/html/mark-all-read", None, &[]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}
