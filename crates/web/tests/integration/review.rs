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
use cf_domains::groups::AccessLevel;
use cf_fixtures::{ForumBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use jiff::civil::date;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn review_years_open_on_new_years_eve(pool: PgPool) {
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .created_at(date(2020, 1, 1).at(0, 0, 0, 0))
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .created_at(date(2025, 6, 1).at(12, 0, 0, 0))
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let inactive = UserBuilder::new().active(false).create(&pool).await;

    for author in [&user, &inactive] {
        MessageBuilder::new()
            .thread(&thread)
            .user_id(author.user_id)
            .content("```css\na { color: rebeccapurple; }\n```")
            .created_at(date(2025, 6, 2).at(21, 0, 0, 0))
            .create(&pool)
            .await;
    }

    let app = App::new(pool).await;
    let next_year = cf_core::time::today().year() + 1;

    let status = |path: String| {
        let app = &app;
        async move { cf_fixtures::get(&path).send(&app.router).await.status() }
    };

    assert_eq!(StatusCode::OK, status("/review/2025".to_owned()).await);
    assert_eq!(StatusCode::NOT_FOUND, status("/review/2019".to_owned()).await);
    assert_eq!(StatusCode::NOT_FOUND, status(format!("/review/{next_year}")).await);
    assert_eq!(StatusCode::NOT_FOUND, status(format!("/users/{}/review/{next_year}", user.user_id)).await);
    assert_eq!(StatusCode::NOT_FOUND, status(format!("/users/{}/review/2025", inactive.user_id)).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn user_review_shows_hours_and_percentile_only_to_the_owner(pool: PgPool) {
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .created_at(date(2020, 1, 1).at(0, 0, 0, 0))
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;

    MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .content("```css\na { color: rebeccapurple; }\n```")
        .created_at(date(2025, 6, 2).at(21, 0, 0, 0))
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let path = format!("/users/{}/review/2025", user.user_id);

    let body = super::body_text(cf_fixtures::get(&path).send(&app.router).await).await;
    assert!(body.contains("<svg class=\"swatch\" aria-hidden=\"true\""));
    assert!(!body.contains("Beiträge nach Uhrzeit"));
    assert!(!body.contains("weniger aktiv"));

    let body = super::body_text(super::get_as(&app, &user, &path).await).await;
    assert!(body.contains("<caption class=\"visually-hidden\">Beiträge nach Uhrzeit</caption>"));
    assert!(body.contains("weniger aktiv"));
}
