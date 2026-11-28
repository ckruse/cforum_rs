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
use cf_domains::accounts::User;
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_domains::messages::Flags;
use cf_fixtures::{
    ForumBuilder, InvisibleThreadBuilder, MessageBuilder, OptionsBuilder, SettingsBuilder, ThreadBuilder, UserBuilder,
};
use jiff::civil::date;
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const BASE: &str = "http://localhost:4001";

fn utc(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> DateTime {
    date(year, month, day).at(hour, minute, 0, 0).into()
}

async fn public_forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(PermissionType::Read)
        .create(pool)
        .await
}

async fn private_forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(PermissionType::Private)
        .create(pool)
        .await
}

async fn thread_at(pool: &PgPool, forum: &Forum, subject: &str, created_at: DateTime) -> cf_domains::threads::Thread {
    ThreadBuilder::new()
        .forum(forum)
        .created_at(created_at)
        .message(MessageBuilder::new().subject(subject))
        .create(pool)
        .await
}

async fn get(app: &App, path: &str, user: Option<&User>) -> (StatusCode, String) {
    let mut request = cf_fixtures::get(path);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    let response = request.send(&app.router).await;
    let status = response.status();

    (status, super::body_text(response).await)
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn years_list_the_months_with_threads(pool: PgPool) {
    let forum = public_forum(&pool, "arch").await;
    let private = private_forum(&pool, "intern").await;
    thread_at(&pool, &forum, "januar", utc(2024, 1, 15, 12, 0)).await;
    thread_at(&pool, &forum, "maerz", utc(2024, 3, 10, 12, 0)).await;
    thread_at(&pool, &forum, "dezember", utc(2023, 12, 1, 12, 0)).await;
    thread_at(&pool, &private, "privat", utc(2022, 5, 5, 12, 0)).await;
    ThreadBuilder::new()
        .forum(&forum)
        .created_at(utc(2021, 6, 1, 12, 0))
        .message(MessageBuilder::new().deleted(true).flags(Flags {
            reason: Some("spam".to_owned()),
            mentions: Vec::new(),
            no_answer_admin: None,
            no_answer: false,
            accepted: false,
            flagged: None,
            flagged_dup_url: None,
            custom_reason: None,
        }))
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&forum)
        .created_at(utc(2020, 2, 2, 12, 0))
        .message(MessageBuilder::new().draft(true))
        .create(&pool)
        .await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool).await;

    let (status, body) = get(&app, "/arch/archive", None).await;
    assert_eq!(StatusCode::OK, status);

    let y2024 = body.find("<h2>2024</h2>").expect("2024");
    let y2023 = body.find("<h2>2023</h2>").expect("2023");
    assert!(y2024 < y2023, "newest year first");
    assert!(body.contains(&format!(r#"href="{BASE}/arch/2024/jan""#)));
    assert!(body.contains(&format!(r#"href="{BASE}/arch/2024/mar""#)));
    assert!(!body.contains("/arch/2024/feb"));

    assert!(body.contains("<h2>2020</h2>"), "drafts are not considered in the overview");

    for hidden in ["<h2>2022</h2>", "<h2>2021</h2>"] {
        assert!(!body.contains(hidden), "{hidden}");
    }

    let (_, all) = get(&app, "/all/archive", None).await;
    assert!(all.contains("<h2>2024</h2>"));
    assert!(!all.contains("<h2>2022</h2>"), "private forum");

    let (status, _) = get(&app, "/intern/archive", None).await;
    assert_eq!(StatusCode::NOT_FOUND, status);

    let (_, admin_body) = get(&app, "/arch/archive?view_all=yes", Some(&admin)).await;
    assert!(admin_body.contains("<h2>2021</h2>"));
    assert!(admin_body.contains(&format!(r#"href="{BASE}/arch/2021/jun?view_all=yes""#)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn a_year_lists_its_months_newest_first(pool: PgPool) {
    let forum = public_forum(&pool, "arch").await;
    thread_at(&pool, &forum, "januar", utc(2024, 1, 15, 12, 0)).await;
    thread_at(&pool, &forum, "maerz", utc(2024, 3, 10, 12, 0)).await;
    thread_at(&pool, &forum, "anderes-jahr", utc(2023, 3, 10, 12, 0)).await;
    thread_at(&pool, &forum, "februar", utc(2024, 1, 31, 23, 30)).await;
    let app = App::new(pool).await;

    let (status, body) = get(&app, "/arch/2024", None).await;
    assert_eq!(StatusCode::OK, status);

    let march = body
        .find(&format!(r#"<a href="{BASE}/arch/2024/mar">März</a>"#))
        .expect("März");
    let february = body
        .find(&format!(r#"<a href="{BASE}/arch/2024/feb">Februar</a>"#))
        .expect("Februar");
    let january = body
        .find(&format!(r#"<a href="{BASE}/arch/2024/jan">Januar</a>"#))
        .expect("Januar");
    assert!(march < february && february < january, "newest month first");
    assert!(!body.contains("/arch/2023/"));

    for invalid in ["/arch/20x4", "/arch/2024x"] {
        let (status, _) = get(&app, invalid, None).await;
        assert_eq!(StatusCode::NOT_FOUND, status, "{invalid}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn a_month_lists_its_threads_oldest_first(pool: PgPool) {
    let forum = public_forum(&pool, "arch").await;
    let private = private_forum(&pool, "intern").await;
    SettingsBuilder::new()
        .forum_id(forum.forum_id)
        .options(OptionsBuilder::new().pagination(Some(2)).build())
        .create(&pool)
        .await;

    let first = thread_at(&pool, &forum, "erster-thread", utc(2024, 1, 2, 10, 0)).await;
    MessageBuilder::new()
        .thread(&first)
        .subject("eine-antwort")
        .create(&pool)
        .await;
    MessageBuilder::new()
        .thread(&first)
        .subject("geloeschte-antwort")
        .deleted(true)
        .flags(Flags {
            reason: Some("spam".to_owned()),
            mentions: Vec::new(),
            no_answer_admin: None,
            no_answer: false,
            accepted: false,
            flagged: None,
            flagged_dup_url: None,
            custom_reason: None,
        })
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&forum)
        .sticky(true)
        .created_at(utc(2024, 1, 2, 11, 0))
        .message(MessageBuilder::new().subject("zweiter-thread"))
        .create(&pool)
        .await;
    thread_at(&pool, &forum, "dritter-thread", utc(2024, 1, 2, 12, 0)).await;
    ThreadBuilder::new()
        .forum(&forum)
        .created_at(utc(2024, 1, 3, 12, 0))
        .message(MessageBuilder::new().subject("geloeschter-thread").deleted(true))
        .create(&pool)
        .await;
    thread_at(&pool, &forum, "berliner-februar", utc(2024, 1, 31, 23, 30)).await;
    thread_at(&pool, &private, "privat", utc(2024, 1, 5, 12, 0)).await;
    let app = App::new(pool).await;

    let (status, body) = get(&app, "/arch/2024/jan", None).await;
    assert_eq!(StatusCode::OK, status);

    let first_pos = body.find("erster-thread").expect("erster-thread");
    let second_pos = body.find("zweiter-thread").expect("zweiter-thread");
    assert!(first_pos < second_pos, "oldest first, sticky threads not on top");
    assert!(body.contains("eine-antwort"), "the whole tree");
    assert!(!body.contains("geloeschte-antwort"), "deleted answers are hidden even with a reason");
    assert!(!body.contains("dritter-thread"), "on the second page");
    assert!(body.contains(&format!(r#"href="{BASE}/arch/2024/jan?p=2""#)));

    for missing in ["geloeschter-thread", "berliner-februar", "privat"] {
        assert!(!body.contains(missing), "{missing}");
    }

    let (status, second) = get(&app, "/arch/2024/jan?p=2", None).await;
    assert_eq!(StatusCode::OK, status);
    assert!(second.contains("dritter-thread"));
    assert!(!second.contains("erster-thread"));

    let (_, february) = get(&app, "/arch/2024/feb", None).await;
    assert!(february.contains("berliner-februar"), "Berlin time");

    let (_, all) = get(&app, "/all/2024/jan", None).await;
    assert!(!all.contains("privat"));

    for invalid in [
        "/arch/2024/01",
        "/arch/2024/foo",
        "/arch/2024/Jan",
        "/arch/2024/jan?p=99",
    ] {
        let (status, _) = get(&app, invalid, None).await;
        assert_eq!(StatusCode::NOT_FOUND, status, "{invalid}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn an_empty_month_is_shown(pool: PgPool) {
    public_forum(&pool, "arch").await;
    let app = App::new(pool).await;

    let (status, body) = get(&app, "/arch/2024/jan", None).await;
    assert_eq!(StatusCode::OK, status);
    assert!(body.contains("Keine Threads vorhanden."));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn hidden_threads_are_shown_in_the_archive(pool: PgPool) {
    let forum = public_forum(&pool, "arch").await;
    let user = UserBuilder::new().create(&pool).await;
    let thread = thread_at(&pool, &forum, "ausgeblendet", utc(2024, 1, 2, 12, 0)).await;
    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let (status, body) = get(&app, "/arch/2024/jan", Some(&user)).await;
    assert_eq!(StatusCode::OK, status);
    assert!(body.contains("ausgeblendet"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn foreign_drafts_are_hidden(pool: PgPool) {
    let forum = public_forum(&pool, "arch").await;
    let author = UserBuilder::new().create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;
    ThreadBuilder::new()
        .forum(&forum)
        .created_at(utc(2024, 1, 2, 12, 0))
        .message(
            MessageBuilder::new()
                .subject("entwurf")
                .draft(true)
                .user_id(author.user_id),
        )
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let (_, own) = get(&app, "/arch/2024/jan", Some(&author)).await;
    assert!(own.contains("entwurf"));

    let (_, foreign) = get(&app, "/arch/2024/jan", Some(&other)).await;
    assert!(!foreign.contains("entwurf"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deleted_threads_are_missing_in_the_overview(pool: PgPool) {
    let forum = public_forum(&pool, "arch").await;
    ThreadBuilder::new()
        .forum(&forum)
        .created_at(utc(2023, 5, 2, 12, 0))
        .message(MessageBuilder::new().subject("geloescht").deleted(true))
        .create(&pool)
        .await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool).await;

    let (_, months) = get(&app, "/arch/2023", None).await;
    assert!(!months.contains("/arch/2023/may"));

    let (_, admin_months) = get(&app, "/arch/2023?view_all=yes", Some(&admin)).await;
    assert!(admin_months.contains(&format!(r#"href="{BASE}/arch/2023/may?view_all=yes""#)));
}
