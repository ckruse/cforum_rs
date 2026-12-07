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

use cf_core::CoreError;
use cf_domains::accounts::{self, EmailConfirmation, ProfileData, ProfileUpdate, RegistrationData};
use cf_domains::auditing::Act;
use cf_domains::effects::Effects;
use cf_domains::live::Affected;
use cf_domains::settings::Options;
use cf_fixtures::UserBuilder;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn registration(username: &str, email: &str) -> RegistrationData {
    RegistrationData {
        username: username.to_owned(),
        email: email.to_owned(),
        password: "a very secret password".to_owned(),
        password_confirmation: "a very secret password".to_owned(),
    }
}

async fn user_count(db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(db)
        .await
        .unwrap()
}

async fn confirmation_token(user_id: i64, db: &PgPool) -> String {
    accounts::create_confirmation_token(user_id, db)
        .await
        .unwrap()
        .expect("user should get a confirmation token")
}

async fn backdate_confirmation(user_id: i64, interval: &str, db: &PgPool) {
    sqlx::query("UPDATE users SET confirmation_sent_at = confirmation_sent_at - $2::interval WHERE user_id = $1")
        .bind(user_id)
        .bind(interval)
        .execute(db)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn validate_registration_reports_field_errors(db: PgPool) {
    UserBuilder::new().username("leia").create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let long_username = "a".repeat(61);
    let long_email = format!("{}@example.org", "a".repeat(244));

    let cases = [
        ("username", "", "luke@example.org", "Bitte geben Sie einen Benutzernamen an!"),
        ("username", "ab", "luke@example.org", "Der Benutzername muss mindestens 3 Zeichen lang sein!"),
        ("username", "ab ", "luke@example.org", "Der Benutzername muss mindestens 3 Zeichen lang sein!"),
        (
            "username",
            long_username.as_str(),
            "luke@example.org",
            "Der Benutzername darf höchstens 60 Zeichen lang sein!",
        ),
        ("username", "LEIA", "luke@example.org", "Der Benutzername ist bereits vergeben!"),
        ("username", "le\u{ad}ia\u{a0}", "luke@example.org", "Der Benutzername ist bereits vergeben!"),
        ("email", "luke", "", "Bitte geben Sie eine E-Mail-Adresse an!"),
        ("email", "luke", "luke.example.org", "Bitte geben Sie eine gültige E-Mail-Adresse an!"),
        ("email", "luke", long_email.as_str(), "Die E-Mail-Adresse darf höchstens 255 Zeichen lang sein!"),
    ];

    for (field, username, email, message) in cases {
        let errors = accounts::validate_registration(&registration(username, email), &[], &mut conn)
            .await
            .unwrap();

        assert_eq!(vec![message], errors.get(field), "{username:?} / {email:?}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_user_creates_unconfirmed_user(db: PgPool) {
    let result = accounts::create_user(&registration("luke", "luke@example.org"), &[], &db)
        .await
        .unwrap();

    let accounts::Create::Created(user) = result else {
        panic!("expected a new user, got {result:?}");
    };

    assert_eq!("luke", user.username);
    assert_eq!(Some("luke@example.org".to_owned()), user.email);
    assert!(!user.is_confirmed());
    assert!(user.encrypted_password.starts_with("$argon2"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_user_reports_taken_email_case_insensitively(db: PgPool) {
    UserBuilder::new().email("leia@example.org").create(&db).await;
    let result = accounts::create_user(&registration("luke", "Leia@Example.org"), &[], &db)
        .await
        .unwrap();

    assert!(matches!(result, accounts::Create::EmailTaken), "{result:?}");
    assert_eq!(1, user_count(&db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_user_rejects_invalid_data(db: PgPool) {
    let result = accounts::create_user(&registration("ab", "luke@example.org"), &[], &db).await;

    assert!(matches!(result, Err(CoreError::Validation(_))), "{result:?}");
    assert_eq!(0, user_count(&db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn confirm_user_confirms_with_valid_token(db: PgPool) {
    let user = UserBuilder::new().unconfirmed().create(&db).await;
    let token = confirmation_token(user.user_id, &db).await;

    let confirmed = accounts::confirm_user(&token, &db).await.unwrap().unwrap();

    assert_eq!(user.user_id, confirmed.user_id);
    assert!(confirmed.is_confirmed());
    assert!(confirmed.confirmation_token.is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn confirmation_token_can_only_be_used_once(db: PgPool) {
    let user = UserBuilder::new().unconfirmed().create(&db).await;
    let token = confirmation_token(user.user_id, &db).await;

    assert!(accounts::confirm_user(&token, &db).await.unwrap().is_some());
    assert!(accounts::confirm_user(&token, &db).await.unwrap().is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn confirm_user_rejects_unknown_and_expired_tokens(db: PgPool) {
    let user = UserBuilder::new().unconfirmed().create(&db).await;
    let token = confirmation_token(user.user_id, &db).await;

    assert!(accounts::confirm_user("unknown", &db).await.unwrap().is_none());

    backdate_confirmation(user.user_id, "25 hours", &db).await;
    assert!(accounts::confirm_user(&token, &db).await.unwrap().is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn confirm_user_rejects_user_in_deletion(db: PgPool) {
    let user = UserBuilder::new().unconfirmed().create(&db).await;
    let token = confirmation_token(user.user_id, &db).await;

    let mut conn = db.acquire().await.unwrap();
    let effects = accounts::delete_user(user.user_id, Act::Destroy, None, &mut conn)
        .await
        .unwrap();

    assert_eq!(effects, Effects::new().access_changed(Affected::Users(vec![user.user_id])));

    assert!(accounts::confirm_user(&token, &db).await.unwrap().is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_confirmation_token_replaces_old_one(db: PgPool) {
    let user = UserBuilder::new().unconfirmed().create(&db).await;
    let old = confirmation_token(user.user_id, &db).await;
    let new = confirmation_token(user.user_id, &db).await;

    assert!(accounts::confirm_user(&old, &db).await.unwrap().is_none());
    assert!(accounts::confirm_user(&new, &db).await.unwrap().is_some());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn no_confirmation_token_for_confirmed_user(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    assert!(
        accounts::create_confirmation_token(user.user_id, &db)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn confirmation_mail_is_rate_limited_for_ten_minutes(db: PgPool) {
    let user = UserBuilder::new().unconfirmed().create(&db).await;

    assert!(accounts::rate_limit_confirmation_mail(user.user_id, &db).await.unwrap());
    assert!(!accounts::rate_limit_confirmation_mail(user.user_id, &db).await.unwrap());

    backdate_confirmation(user.user_id, "11 minutes", &db).await;
    assert!(accounts::rate_limit_confirmation_mail(user.user_id, &db).await.unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn confirmation_mail_rate_limit_applies_to_confirmed_users(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    assert!(accounts::rate_limit_confirmation_mail(user.user_id, &db).await.unwrap());
    assert!(!accounts::rate_limit_confirmation_mail(user.user_id, &db).await.unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn confirmation_mails_do_not_extend_email_change_tokens(db: PgPool) {
    let user = UserBuilder::new()
        .unconfirmed_email("new@example.org")
        .create(&db)
        .await;
    let token = accounts::create_email_change_token(user.user_id, &db)
        .await
        .unwrap()
        .unwrap();

    sqlx::query(
        "UPDATE users SET email_change_sent_at = email_change_sent_at - interval '25 hours' WHERE user_id = $1",
    )
    .bind(user.user_id)
    .execute(&db)
    .await
    .unwrap();

    assert!(accounts::rate_limit_confirmation_mail(user.user_id, &db).await.unwrap());

    let mut conn = db.acquire().await.unwrap();
    let (confirmation, _) = accounts::confirm_email_change(&token, &mut conn).await.unwrap();
    assert!(matches!(confirmation, EmailConfirmation::Invalid));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn email_change_token_is_rate_limited_for_ten_minutes(db: PgPool) {
    let user = UserBuilder::new()
        .unconfirmed_email("new@example.org")
        .create(&db)
        .await;

    assert!(
        accounts::create_email_change_token(user.user_id, &db)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        accounts::create_email_change_token(user.user_id, &db)
            .await
            .unwrap()
            .is_none()
    );

    sqlx::query(
        "UPDATE users SET email_change_sent_at = email_change_sent_at - interval '11 minutes' WHERE user_id = $1",
    )
    .bind(user.user_id)
    .execute(&db)
    .await
    .unwrap();

    assert!(
        accounts::create_email_change_token(user.user_id, &db)
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn changing_email_again_invalidates_pending_token(db: PgPool) {
    let user = UserBuilder::new()
        .password("secret123")
        .unconfirmed_email("first@example.org")
        .create(&db)
        .await;
    let token = accounts::create_email_change_token(user.user_id, &db)
        .await
        .unwrap()
        .unwrap();
    let user = accounts::get_active_user(user.user_id, &db).await.unwrap().unwrap();

    let data = ProfileData {
        username: user.username.clone(),
        email: "second@example.org".to_owned(),
        password: "secret123".to_owned(),
        settings: HashMap::new(),
    };

    let mut conn = db.acquire().await.unwrap();
    let (update, _) = accounts::update_profile(&user, &data, &Options::default(), user.user_id, &mut conn)
        .await
        .unwrap();
    assert!(matches!(update, ProfileUpdate::EmailChanged { mail_at: Some(_) }));

    let (confirmation, _) = accounts::confirm_email_change(&token, &mut conn).await.unwrap();
    assert!(matches!(confirmation, EmailConfirmation::Invalid));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn discarding_email_change_invalidates_pending_token(db: PgPool) {
    let user = UserBuilder::new()
        .unconfirmed_email("first@example.org")
        .create(&db)
        .await;
    let token = accounts::create_email_change_token(user.user_id, &db)
        .await
        .unwrap()
        .unwrap();

    let mut conn = db.acquire().await.unwrap();
    let _effects = accounts::discard_email_change(user.user_id, user.user_id, &mut conn)
        .await
        .unwrap();

    let discarded = accounts::get_active_user(user.user_id, &db).await.unwrap().unwrap();
    assert_eq!(None, discarded.unconfirmed_email);

    let (confirmation, _) = accounts::confirm_email_change(&token, &mut conn).await.unwrap();
    assert!(matches!(confirmation, EmailConfirmation::Invalid));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn validate_registration_rejects_denylisted_usernames(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();

    let errors = accounts::validate_registration(
        &registration("Administrator", "luke@example.org"),
        &["^admin".to_owned()],
        &mut conn,
    )
    .await
    .unwrap();

    assert_eq!(vec!["Dieser Benutzername ist nicht erlaubt!"], errors.get("username"));
}
