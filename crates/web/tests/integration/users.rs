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
use cf_domains::groups::PermissionType;
use cf_fixtures::{
    BadgeBuilder, BadgeUserBuilder, ForumBuilder, MessageBuilder, OptionsBuilder, ScoreBuilder, SettingsBuilder,
    ThreadBuilder, UserBuilder, VoteBuilder,
};
use jiff::civil::date;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, robots};

async fn public_forum(pool: &PgPool) -> Forum {
    ForumBuilder::new()
        .slug("profile")
        .standard_permission(PermissionType::Read)
        .create(pool)
        .await
}

async fn upvote(pool: &PgPool, voter_id: i64, message_id: i64, author_id: i64) {
    let vote_id = VoteBuilder::new()
        .user_id(voter_id)
        .message_id(message_id)
        .create(pool)
        .await;

    ScoreBuilder::new()
        .user_id(author_id)
        .vote_id(vote_id)
        .value(10)
        .create(pool)
        .await;
}

async fn penalty(pool: &PgPool, user_id: i64, message_id: i64) {
    ScoreBuilder::new()
        .user_id(user_id)
        .message_id(message_id)
        .value(-1)
        .create(pool)
        .await;
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_lists_only_public_matching_users(pool: PgPool) {
    UserBuilder::new().username("Anna").score(5).create(&pool).await;
    UserBuilder::new().username("Annabell").score(50).create(&pool).await;
    UserBuilder::new().username("Bernd").create(&pool).await;
    UserBuilder::new()
        .username("Anna Inaktiv")
        .active(false)
        .create(&pool)
        .await;
    UserBuilder::new()
        .username("Anna Unbestätigt")
        .unconfirmed()
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get("/users?s=anna&sort=score&dir=desc")
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    let annabell = body.find("loading=\"lazy\"> Annabell</a>").expect("Annabell is listed");
    let anna = body.find("loading=\"lazy\"> Anna</a>").expect("Anna is listed");

    assert!(annabell < anna);
    assert!(!body.contains("Bernd"));
    assert!(!body.contains("Inaktiv"));
    assert!(!body.contains("Unbestätigt"));
    assert!(body.contains("aria-sort=\"descending\""));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_is_not_found_for_unknown_and_inactive_users(pool: PgPool) {
    let inactive = UserBuilder::new().username("Inaktiv").active(false).create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;

    let app = App::new(pool).await;

    let response = cf_fixtures::get("/users/4711").send(&app.router).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());

    let path = format!("/users/{}", inactive.user_id);
    let response = cf_fixtures::get(&path).send(&app.router).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());

    let session = super::logged_in_session(&app.store, &admin).await;
    let response = cf_fixtures::get(&path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_reveals_email_only_to_the_owner(pool: PgPool) {
    let user = UserBuilder::new().email("owner@example.org").create(&pool).await;
    let other = UserBuilder::new().create(&pool).await;

    let app = App::new(pool).await;
    let path = format!("/users/{}", user.user_id);

    let session = super::logged_in_session(&app.store, &other).await;
    let response = cf_fixtures::get(&path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert!(!super::body_text(response).await.contains("owner@example.org"));

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get(&path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert!(super::body_text(response).await.contains("owner@example.org"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_hides_personal_data_until_a_message_is_old_enough(pool: PgPool) {
    let forum = public_forum(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let fresh = UserBuilder::new().create(&pool).await;
    let veteran = UserBuilder::new().create(&pool).await;

    for user in [&fresh, &veteran] {
        SettingsBuilder::new()
            .user_id(user.user_id)
            .options(
                OptionsBuilder::new()
                    .url(Some("https://example.org/home".to_owned()))
                    .build(),
            )
            .create(&pool)
            .await;
    }

    MessageBuilder::new()
        .thread(&thread)
        .user_id(fresh.user_id)
        .create(&pool)
        .await;
    MessageBuilder::new()
        .thread(&thread)
        .user_id(veteran.user_id)
        .created_at(date(2024, 3, 10).at(12, 0, 0, 0))
        .create(&pool)
        .await;

    let app = App::new(pool).await;

    let response = cf_fixtures::get(&format!("/users/{}", fresh.user_id))
        .send(&app.router)
        .await;
    assert!(!super::body_text(response).await.contains("https://example.org/home"));

    let response = cf_fixtures::get(&format!("/users/{}", veteran.user_id))
        .send(&app.router)
        .await;
    let body = super::body_text(response).await;
    assert!(body.contains("<a class=\"u-url\" href=\"https://example.org/home\" rel=\"nofollow\">"));
    assert!(body.contains("<time datetime=\"2024-03\">März 2024</time>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_links_the_mastodon_account_with_rel_me(pool: PgPool) {
    let forum = public_forum(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;

    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(
            OptionsBuilder::new()
                .mastodon(Some("https://Chaos.Social/@rudi/".to_owned()))
                .build(),
        )
        .create(&pool)
        .await;

    MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .created_at(date(2024, 3, 10).at(12, 0, 0, 0))
        .create(&pool)
        .await;

    let app = App::new(pool).await;

    let response = cf_fixtures::get(&format!("/users/{}", user.user_id))
        .send(&app.router)
        .await;
    let body = super::body_text(response).await;
    assert!(
        body.contains(r#"<a class="u-url" href="https://chaos.social/@rudi" rel="me nofollow">@rudi@chaos.social</a>"#),
        "{body}"
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_lists_negative_scores_and_badges(pool: PgPool) {
    let forum = public_forum(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let message = MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .subject("bewerteter Beitrag")
        .create(&pool)
        .await;
    let badge = BadgeBuilder::new()
        .name("Schreiberling")
        .slug("schreiberling")
        .create(&pool)
        .await;

    BadgeUserBuilder::new().badge(&badge).user(&user).create(&pool).await;

    for _ in 0..2 {
        let voter = UserBuilder::new().create(&pool).await;
        upvote(&pool, voter.user_id, message.message_id, user.user_id).await;
    }

    penalty(&pool, user.user_id, message.message_id).await;

    let app = App::new(pool).await;
    let path = format!("/users/{}", user.user_id);

    let body = super::body_text(cf_fixtures::get(&path).send(&app.router).await).await;
    assert!(body.contains("erhaltene Bewertungen"));
    assert!(body.contains("2-mal +10 Punkte"));
    assert!(!body.contains("−1 Punkte"));
    assert!(body.contains("<a href=\"http://localhost:4001/badges/schreiberling\">Schreiberling</a>"));

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get(&path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    let body = super::body_text(response).await;
    assert!(body.contains("Bewertungsverlauf"));
    assert!(body.contains("−1 Punkte"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn messages_lists_visible_messages_of_the_user(pool: PgPool) {
    let forum = public_forum(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;

    MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .subject("sichtbarer Beitrag")
        .create(&pool)
        .await;
    MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .subject("gelöschter Beitrag")
        .deleted(true)
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get(&format!("/users/{}/messages", user.user_id))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("sichtbarer Beitrag"));
    assert!(!body.contains("gelöschter Beitrag"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn scores_hides_negative_points_from_others(pool: PgPool) {
    let forum = public_forum(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let voter = UserBuilder::new().create(&pool).await;
    let message = MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .create(&pool)
        .await;

    upvote(&pool, voter.user_id, message.message_id, user.user_id).await;
    penalty(&pool, user.user_id, message.message_id).await;

    let app = App::new(pool).await;
    let path = format!("/users/{}/scores", user.user_id);

    let body = super::body_text(cf_fixtures::get(&path).send(&app.router).await).await;
    assert!(body.contains("+10 Punkte"));
    assert!(!body.contains("−1 Punkte"));

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get(&path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    let body = super::body_text(response).await;
    assert!(body.contains("+10 Punkte"));
    assert!(body.contains("−1 Punkte"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn votes_are_only_visible_to_the_voter(pool: PgPool) {
    let forum = public_forum(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let author = UserBuilder::new().create(&pool).await;
    let voter = UserBuilder::new().create(&pool).await;
    let message = MessageBuilder::new()
        .thread(&thread)
        .user_id(author.user_id)
        .subject("gevoteter Beitrag")
        .create(&pool)
        .await;

    upvote(&pool, voter.user_id, message.message_id, author.user_id).await;

    let app = App::new(pool).await;
    let path = format!("/users/{}/votes", voter.user_id);

    let response = cf_fixtures::get(&path).send(&app.router).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());

    let session = super::logged_in_session(&app.store, &author).await;
    let response = cf_fixtures::get(&path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());

    let session = super::logged_in_session(&app.store, &voter).await;
    let response = cf_fixtures::get(&path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, response.status());
    assert!(super::body_text(response).await.contains("gevoteter Beitrag"));
}

async fn in_deletion(pool: &PgPool, user_id: i64) -> bool {
    sqlx::query_scalar("SELECT in_deletion FROM users WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_is_forbidden_for_strangers(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let stranger = UserBuilder::new().create(&pool).await;

    let app = App::new(pool).await;
    let path = format!("/users/{}/delete", user.user_id);

    let response = cf_fixtures::get(&path).send(&app.router).await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());

    let session = super::logged_in_session(&app.store, &stranger).await;
    let response = cf_fixtures::post(&path)
        .cookie(super::session_cookie(session))
        .form(&[])
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_own_account_needs_the_password(pool: PgPool) {
    let user = UserBuilder::new().password("ein langes Passwort").create(&pool).await;

    let app = App::new(pool.clone()).await;
    let path = format!("/users/{}/delete", user.user_id);

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::post(&path)
        .cookie(super::session_cookie(session))
        .form(&[("password", "falsch")])
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert!(!in_deletion(&pool, user.user_id).await);

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::post(&path)
        .cookie(super::session_cookie(session))
        .form(&[("password", "ein langes Passwort")])
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/users/deletion-started"), super::location(&response));
    assert!(in_deletion(&pool, user.user_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_deletes_other_users_without_password(pool: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;

    let app = App::new(pool.clone()).await;
    let session = super::logged_in_session(&app.store, &admin).await;
    let response = cf_fixtures::post(&format!("/users/{}/delete", user.user_id))
        .cookie(super::session_cookie(session))
        .form(&[])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/users"), super::location(&response));
    assert!(in_deletion(&pool, user.user_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn last_admin_cannot_be_deleted(pool: PgPool) {
    let admin = UserBuilder::new()
        .admin(true)
        .password("ein langes Passwort")
        .create(&pool)
        .await;

    let app = App::new(pool.clone()).await;
    let session = super::logged_in_session(&app.store, &admin).await;
    let response = cf_fixtures::post(&format!("/users/{}/delete", admin.user_id))
        .cookie(super::session_cookie(session))
        .form(&[("password", "ein langes Passwort")])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert!(
        super::body_text(response)
            .await
            .contains("Der letzte aktive Administrator kann nicht gelöscht werden.")
    );
    assert!(!in_deletion(&pool, admin.user_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_is_noindex_and_sort_links_are_nofollow(pool: PgPool) {
    UserBuilder::new().username("Anna").create(&pool).await;
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/users").send(&app.router).await;
    assert_eq!(StatusCode::OK, response.status());
    assert_eq!(Some("noindex, follow"), robots(&response));

    let body = super::body_text(response).await;
    assert!(body.contains("sort=score&#38;dir=asc\" rel=\"nofollow\">Punkte</a>"), "{body}");
}
