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

use axum::http::StatusCode;
use cf_fixtures::{UserBuilder, UserExportBuilder};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const PASSWORD: &str = "ein langes Passwort";

fn hours_from_now(hours: i64) -> DateTime {
    (Timestamp::now() + SignedDuration::from_hours(hours))
        .to_zoned_datetime(TimeZone::UTC)
        .datetime()
        .into()
}

async fn queued_exports(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE job_name = 'UserExportJob'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn requesting_an_export_needs_the_password(pool: PgPool) {
    let user = UserBuilder::new().password(PASSWORD).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/users/{}/export", user.user_id);

    let rejected = super::post_as(&app, &user, &path, &[("password", "falsch")]).await;
    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, rejected.status());
    assert_eq!(0, queued_exports(&pool).await);

    let accepted = super::post_as(&app, &user, &path, &[("password", PASSWORD)]).await;
    assert_eq!(StatusCode::SEE_OTHER, accepted.status());
    assert_eq!(Some(format!("http://localhost:4001{path}").as_str()), super::location(&accepted));
    assert_eq!(1, queued_exports(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn others_may_not_access_an_export(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let admin = super::admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let page = super::get_as(&app, &admin, &format!("/users/{}/export", user.user_id)).await;
    let download = super::get_as(&app, &admin, &format!("/users/{}/export/download", user.user_id)).await;

    assert_eq!(StatusCode::FORBIDDEN, page.status());
    assert_eq!(StatusCode::FORBIDDEN, download.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn finished_export_is_downloaded_as_attachment(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    std::fs::create_dir_all(&app.state.config.export_dir).unwrap();
    std::fs::write(app.state.config.export_dir.join("ready.zip"), b"zip").unwrap();

    UserExportBuilder::new()
        .user(&user)
        .file_name("ready.zip")
        .finished_at(hours_from_now(0))
        .expires_at(hours_from_now(24 * 7))
        .create(&pool)
        .await;

    let response = super::get_as(&app, &user, &format!("/users/{}/export/download", user.user_id)).await;

    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(Some("application/zip"), super::header(&response, "content-type"));
    assert!(super::header(&response, "content-disposition").is_some_and(|value| value.starts_with("attachment;")));
    assert_eq!("zip", super::body_text(response).await);
}
