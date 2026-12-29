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
use cf_domains::accounts::{self, EmailChangeMailerJob, EmailChangeNoticeMailerJob, User};
use cf_domains::groups::AccessLevel;
use cf_domains::settings::StandardView;
use cf_fixtures::{ForumBuilder, MessageBuilder, OptionsBuilder, SettingsBuilder, ThreadBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use serde_json::json;
use sqlx::PgPool;

use super::App;

async fn update(app: &App, editor: &User, user: &User, form: &[(&str, &str)]) -> Response<Body> {
    let session = super::logged_in_session(&app.store, editor).await;

    cf_fixtures::post(&format!("/users/{}/edit", user.user_id))
        .form(form)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn stored_options(pool: &PgPool, user: &User) -> serde_json::Value {
    sqlx::query_scalar("SELECT options FROM settings WHERE user_id = $1")
        .bind(user.user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn only_the_user_and_admins_may_edit(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let stranger = UserBuilder::new().create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool).await;
    let path = format!("/users/{}/edit", user.user_id);

    assert_eq!(StatusCode::FORBIDDEN, super::get_as(&app, &stranger, &path).await.status());
    assert_eq!(StatusCode::OK, super::get_as(&app, &admin, &path).await.status());
    assert_eq!(StatusCode::OK, super::get_as(&app, &user, &path).await.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn saving_stores_submitted_values_and_keeps_unknown_keys(pool: PgPool) {
    let user = UserBuilder::new().email("han@example.org").create(&pool).await;
    SettingsBuilder::new()
        .user_id(user.user_id)
        .raw_options(json!({ "hide_repeating_date": "yes", "fold_quotes": "yes" }))
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let response = update(
        &app,
        &user,
        &user,
        &[
            ("username", &user.username),
            ("user_email", "han@example.org"),
            ("fold_quotes", "no"),
            ("highlight_self", "no"),
            ("highlight_self", "no"),
            ("sort_messages", "ascending"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        stored_options(&pool, &user).await,
        json!({ "hide_repeating_date": "yes", "fold_quotes": "no", "highlight_self": "no", "sort_messages": "ascending" })
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn saved_default_view_wins_over_forum_setting(pool: PgPool) {
    let user = UserBuilder::new().email("han@example.org").create(&pool).await;
    let forum = super::public_forum(&pool, "show").await;
    SettingsBuilder::new()
        .forum_id(forum.forum_id)
        .options(
            OptionsBuilder::new()
                .standard_view(Some(StandardView::ThreadView))
                .build(),
        )
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/show")
        .message(MessageBuilder::new().content("Inhalt der Wurzel"))
        .create(&pool)
        .await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let app = App::new(pool).await;
    let path = format!("/{}{}/{}", forum.slug, thread.slug, answer.message_id);

    let body = super::body_text(super::get_as(&app, &user, &path).await).await;
    assert!(!body.contains("Inhalt der Wurzel"), "{body}");

    let response = update(
        &app,
        &user,
        &user,
        &[
            ("username", &user.username),
            ("user_email", "han@example.org"),
            ("standard_view", "nested-view"),
        ],
    )
    .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let body = super::body_text(super::get_as(&app, &user, &path).await).await;
    assert!(body.contains("Inhalt der Wurzel"), "{body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unchanged_short_legacy_usernames_can_be_saved(pool: PgPool) {
    let user = UserBuilder::new()
        .username("ab")
        .email("ab@example.org")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let response = update(
        &app,
        &user,
        &user,
        &[
            ("username", "ab"),
            ("user_email", "ab@example.org"),
            ("own_css", "body { color: hotpink }"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn invalid_values_are_shown_again(pool: PgPool) {
    let user = UserBuilder::new().email("han@example.org").create(&pool).await;
    let app = App::new(pool).await;

    let response = update(
        &app,
        &user,
        &user,
        &[
            ("username", &user.username),
            ("user_email", "han@example.org"),
            ("own_css_file", "http://example.org/my.css"),
        ],
    )
    .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("Die Adresse muss mit https:// beginnen!"), "{body}");
    assert!(body.contains(r#"value="http://example.org/my.css""#), "{body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn mastodon_accounts_are_validated(pool: PgPool) {
    let user = UserBuilder::new().email("han@example.org").create(&pool).await;
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let response = update(
        &app,
        &user,
        &user,
        &[
            ("username", &user.username),
            ("user_email", "han@example.org"),
            ("mastodon", "rudi"),
        ],
    )
    .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("Bitte geben Sie den Account als @name@instanz oder als Profil-Adresse an!"), "{body}");

    let response = update(
        &app,
        &user,
        &user,
        &[
            ("username", &user.username),
            ("user_email", "han@example.org"),
            ("mastodon", "@rudi@chaos.social"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(stored_options(&pool, &user).await, json!({ "mastodon": "@rudi@chaos.social" }));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn email_changes_take_effect_after_confirmation(pool: PgPool) {
    let user = UserBuilder::new()
        .email("han@example.org")
        .password("secret123")
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let form = [("username", user.username.as_str()), ("user_email", "solo@example.org")];

    let response = update(&app, &user, &user, &[form.as_slice(), &[("current_password", "wrong")]].concat()).await;
    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let unchanged = accounts::get_active_user(user.user_id, &pool).await.unwrap().unwrap();
    assert_eq!(None, unchanged.unconfirmed_email);

    let response = update(&app, &user, &user, &[form.as_slice(), &[("current_password", "secret123")]].concat()).await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let pending = accounts::get_active_user(user.user_id, &pool).await.unwrap().unwrap();
    assert_eq!(pending.email.as_deref(), Some("han@example.org"));
    assert_eq!(pending.unconfirmed_email.as_deref(), Some("solo@example.org"));

    EmailChangeMailerJob { user_id: user.user_id }
        .execute(app.state.clone(), &cf_fixtures::job_model::<EmailChangeMailerJob>())
        .await
        .expect("mail should be sent");

    EmailChangeNoticeMailerJob {
        user_id: user.user_id,
        email: "han@example.org".to_owned(),
        new_email: "solo@example.org".to_owned(),
    }
    .execute(app.state.clone(), &cf_fixtures::job_model::<EmailChangeNoticeMailerJob>())
    .await
    .expect("notice should be sent");

    let sent = app.state.outbox.sent();
    assert_eq!("solo@example.org", sent[0].to_email);
    assert_eq!("han@example.org", sent[1].to_email);
    assert!(sent[1].text.contains("s…@example.org"));

    let token = sent[0]
        .text
        .split("token=")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap();

    assert!(accounts::confirm_user(token, &pool).await.unwrap().is_none());

    let response = cf_fixtures::get(&format!("/users/confirm-email?token={token}"))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, response.status());

    let pending = accounts::get_active_user(user.user_id, &pool).await.unwrap().unwrap();
    assert_eq!(pending.email.as_deref(), Some("han@example.org"));

    let response = cf_fixtures::post("/users/confirm-email")
        .form(&[("token", token)])
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let confirmed = accounts::get_active_user(user.user_id, &pool).await.unwrap().unwrap();
    assert_eq!(confirmed.email.as_deref(), Some("solo@example.org"));
    assert_eq!(confirmed.unconfirmed_email, None);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn avatars_are_converted_and_removed(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;
    let session = super::logged_in_session(&app.store, &user).await;

    let mut jpeg = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(300, 200)
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)
        .unwrap();

    let response = cf_fixtures::post(&format!("/users/{}/avatar", user.user_id))
        .multipart("avatar", "ich.jpg", &jpeg.into_inner())
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let stored = accounts::get_active_user(user.user_id, &pool).await.unwrap().unwrap();
    let file_name = stored.avatar_file_name.expect("avatar should be stored");
    let dir = app.state.config.avatar_dir.join(format!("000/000/{:03}", user.user_id));

    let medium = image::open(dir.join("medium").join(&file_name)).unwrap();
    assert_eq!((medium.width(), medium.height()), (100, 100));
    assert!(dir.join("thumb").join(&file_name).exists());

    let url = format!("/uploads/users/avatars/000/000/{:03}/medium/{file_name}", user.user_id);
    let response = cf_fixtures::get(&url).send(&app.router).await;
    assert_eq!(StatusCode::OK, response.status());

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::post(&format!("/users/{}/avatar/delete", user.user_id))
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let stored = accounts::get_active_user(user.user_id, &pool).await.unwrap().unwrap();
    assert_eq!(stored.avatar_file_name, None);
    assert!(!dir.join("medium").join(&file_name).exists());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn own_css_is_disabled_on_the_edit_page(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(
            OptionsBuilder::new()
                .own_css(Some("body { color: hotpink }".to_owned()))
                .build(),
        )
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let elsewhere = super::body_text(super::get_as(&app, &user, &format!("/users/{}", user.user_id)).await).await;
    assert!(elsewhere.contains("<style>body { color: hotpink }</style>"), "{elsewhere}");

    let edit = super::body_text(super::get_as(&app, &user, &format!("/users/{}/edit", user.user_id)).await).await;
    assert!(!edit.contains("<style>body { color: hotpink }</style>"), "{edit}");
}
