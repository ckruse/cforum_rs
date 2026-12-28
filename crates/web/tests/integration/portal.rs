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
use cf_domains::forums::Forum;
use cf_domains::groups::AccessLevel;
use cf_fixtures::{
    ForumBuilder, MessageBuilder, OptionsBuilder, ReadMessageBuilder, SettingsBuilder, ThreadBuilder, UserBuilder,
};
use jiff::ToSpan;
use jiff::civil::Date;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn shows_threads_of_visible_forums_only(pool: PgPool) {
    let public = ForumBuilder::new()
        .name("Öffentlich")
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    let private = ForumBuilder::new().name("Geheim").create(&pool).await;
    ThreadBuilder::new()
        .forum(&public)
        .message(MessageBuilder::new().subject("Sichtbarer Thread"))
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&private)
        .message(MessageBuilder::new().subject("Geheimer Thread"))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/").send(&app.router).await;
    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains(&format!("id=\"portal-forum-{}\"", public.forum_id)));
    assert!(!body.contains(&format!("id=\"portal-forum-{}\"", private.forum_id)));
    assert!(body.contains("Sichtbarer Thread"));
    assert!(!body.contains("Geheimer Thread"));
    assert!(!body.contains("cf-portal-unread"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn shows_unread_counts_for_logged_in_users(pool: PgPool) {
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    MessageBuilder::new().thread(&thread).create(&pool).await;
    ReadMessageBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&pool)
        .await;
    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;

    let response = cf_fixtures::get("/")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("1 ungelesene Nachricht in 1 Thread"));
}

async fn thread_years_ago(forum: &Forum, subject: &str, years: i16, pool: &PgPool) {
    thread_on(forum, subject, years_ago(years), 3, pool).await;
}

fn years_ago(years: i16) -> Date {
    cf_core::time::today().checked_sub(years.years()).expect("valid date")
}

async fn thread_on(forum: &Forum, subject: &str, day: Date, answers: usize, pool: &PgPool) {
    let created_at = cf_core::time::utc_midnight(day)
        .to_jiff()
        .checked_add(12.hours())
        .expect("valid datetime");

    let thread = ThreadBuilder::new()
        .forum(forum)
        .archived(true)
        .created_at(created_at)
        .message(MessageBuilder::new().subject(subject))
        .create(pool)
        .await;

    for _ in 0..answers {
        MessageBuilder::new()
            .thread(&thread)
            .created_at(created_at)
            .create(pool)
            .await;
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn shows_threads_from_this_day_of_public_forums(pool: PgPool) {
    let public = ForumBuilder::new()
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    let private = ForumBuilder::new().create(&pool).await;
    thread_years_ago(&public, "Frames oder Tabellen?", 20, &pool).await;
    thread_years_ago(&private, "Geheimes Jubiläum", 20, &pool).await;
    let app = App::new(pool).await;

    let portal = super::body_text(cf_fixtures::get("/").send(&app.router).await).await;
    assert!(portal.contains("vor 20 Jahren"));
    assert!(portal.contains("Frames oder Tabellen?"));
    assert!(!portal.contains("Geheimes Jubiläum"));

    let all = super::body_text(cf_fixtures::get("/all").send(&app.router).await).await;
    assert!(all.contains("<section class=\"cf-on-this-day compact\""));
    assert!(all.contains("Frames oder Tabellen?"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn fills_years_without_a_matching_thread_on_this_day(pool: PgPool) {
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    let day_before = years_ago(20).yesterday().expect("valid date");
    thread_on(&forum, "Kaum beantwortet", years_ago(20), 1, &pool).await;
    thread_on(&forum, "Vom Vortag", day_before, 3, &pool).await;
    thread_on(&forum, "Nur eine Antwort", years_ago(15), 1, &pool).await;
    let app = App::new(pool).await;

    let portal = super::body_text(cf_fixtures::get("/").send(&app.router).await).await;
    assert!(portal.contains("Vom Vortag"));
    assert!(portal.contains(&format!("{} · ", day_before.strftime("%d.%m.%Y"))));
    assert!(!portal.contains("Kaum beantwortet"));
    assert!(portal.contains("Nur eine Antwort"));
    assert!(!portal.contains(&format!("{} · ", years_ago(15).strftime("%d.%m.%Y"))));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn rotates_threads_of_the_nearest_day_in_gaps(pool: PgPool) {
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    let one_day_before = years_ago(20).checked_sub(1.day()).expect("valid date");
    let two_days_before = years_ago(15).checked_sub(2.days()).expect("valid date");
    thread_on(&forum, "Vortag, vier Antworten", one_day_before, 4, &pool).await;
    thread_on(&forum, "Vortag, drei Antworten", one_day_before, 3, &pool).await;
    thread_on(&forum, "Vorvortag, vier Antworten", two_days_before, 4, &pool).await;
    thread_on(&forum, "Vorvortag, drei Antworten", two_days_before, 3, &pool).await;
    let app = App::new(pool).await;

    let portal = super::body_text(cf_fixtures::get("/").send(&app.router).await).await;
    assert!(portal.contains("Vortag, drei Antworten"));
    assert!(!portal.contains("Vortag, vier Antworten"));
    assert!(portal.contains("Vorvortag, vier Antworten"));
    assert!(!portal.contains("Vorvortag, drei Antworten"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn hides_threads_from_this_day_in_thread_list_when_disabled(pool: PgPool) {
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    thread_years_ago(&forum, "Frames oder Tabellen?", 20, &pool).await;
    let user = UserBuilder::new().create(&pool).await;
    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(OptionsBuilder::new().show_on_this_day(Some(false)).build())
        .create(&pool)
        .await;
    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;

    let all = cf_fixtures::get("/all")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert!(!super::body_text(all).await.contains("cf-on-this-day"));

    let portal = cf_fixtures::get("/")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert!(super::body_text(portal).await.contains("Frames oder Tabellen?"));
}
