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

use cf_core::text::normalize_name;
use cf_core::validations::{self, FieldErrors};
use cf_core::{CoreError, time};
use cf_jobs::EnqueueOpts;
use jiff::SignedDuration;
use jiff::tz::TimeZone;
use jiff_sqlx::{DateTime, ToSqlx};
use sqlx::{Connection, PgConnection, PgExecutor};
use tokio::time::Instant;

use super::{
    EmailChangeMailerJob, EmailChangeNoticeMailerJob, User, authentication, generate_token, hash_token, parse_mastodon,
    validate_email, validate_username,
};
use crate::auditing::{self, Act};
use crate::effects::Effects;
use crate::live::Affected;
use crate::settings::{self, Options};

#[derive(Debug, Clone)]
pub struct ProfileData {
    pub username: String,
    pub email: String,
    pub password: String,
    pub settings: HashMap<String, String>,
}

const MAX_SIGNATURE_LENGTH: usize = 1024;
const EMAIL_CHANGE_INTERVAL_MINUTES: i32 = 10;

#[derive(Debug, PartialEq, Eq)]
pub enum ProfileUpdate {
    Updated,
    EmailChanged { mail_at: Option<DateTime> },
}

#[derive(Debug, PartialEq, Eq)]
pub enum EmailConfirmation {
    Confirmed(i64),
    Taken,
    Invalid,
}

pub async fn validate_profile(
    data: &ProfileData,
    user: &User,
    conf: &Options,
    db: impl PgExecutor<'_>,
) -> Result<FieldErrors, CoreError> {
    let mut errors = FieldErrors::new();

    let nick_denylist = conf.nick_black_list.clone().unwrap_or_default();
    validate_username(&mut errors, &data.username, &nick_denylist, Some(user.user_id), db).await?;

    validate_email(&mut errors, "user_email", &data.email);

    if email_changed(user, &data.email) && !user.is_confirmed() {
        errors.add("user_email", "Bitte bestätigen Sie zuerst Ihr Benutzerkonto!");
    }

    let options = settings::parse_user_options(&data.settings, &mut errors);
    validate_options(&mut errors, &options, conf);

    Ok(errors)
}

fn validate_options(errors: &mut FieldErrors, options: &Options, conf: &Options) {
    validations::url_format(
        errors,
        "url",
        options.url.as_deref(),
        "Die Adresse muss mit http:// oder https:// beginnen!",
        "Die Adresse ist ungültig!",
    );

    validations::denylist(
        errors,
        "url",
        options.url.as_deref(),
        conf.url_black_list.as_deref().unwrap_or_default(),
        "Die Adresse sieht nach Spam aus!",
    );

    if options
        .mastodon
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty() && parse_mastodon(value).is_none())
    {
        errors.add("mastodon", "Bitte geben Sie den Account als @name@instanz oder als Profil-Adresse an!");
    }

    for (field, value) in [
        ("own_css_file", options.own_css_file.as_deref()),
        ("own_js_file", options.own_js_file.as_deref()),
    ] {
        settings::https_url(errors, field, value);
    }

    for (field, value) in [
        ("date_format_default", options.date_format_default.as_deref()),
        ("date_format_index", options.date_format_index.as_deref()),
        ("date_format_post", options.date_format_post.as_deref()),
    ] {
        settings::date_format(errors, field, value);
    }

    if options.autorefresh.is_some_and(|minutes| minutes < 0) {
        errors.add("autorefresh", "Der Wert darf nicht negativ sein!");
    }

    validations::max_length(
        errors,
        "signature",
        options.signature.as_deref(),
        MAX_SIGNATURE_LENGTH,
        "Die Signatur darf höchstens 1024 Zeichen lang sein!",
    );
}

fn email_changed(user: &User, email: &str) -> bool {
    user.email
        .as_deref()
        .is_none_or(|current| !current.eq_ignore_ascii_case(email.trim()))
}

fn email_pending(user: &User, email: &str) -> bool {
    user.unconfirmed_email
        .as_deref()
        .is_some_and(|pending| pending.eq_ignore_ascii_case(email.trim()))
}

fn email_change_mail_at(user: &User) -> Option<DateTime> {
    let sent_at = user.email_change_sent_at?.to_jiff();
    let due = sent_at
        .checked_add(SignedDuration::from_mins(i64::from(EMAIL_CHANGE_INTERVAL_MINUTES)))
        .ok()?;

    (due > time::now_utc()).then(|| due.to_sqlx())
}

async fn check_current_password(errors: &mut FieldErrors, user: &User, password: &str) {
    if password.is_empty() {
        errors.add("current_password", "Bitte geben Sie zum Ändern der E-Mail-Adresse Ihr aktuelles Passwort an!");
        return;
    }

    let deadline = Instant::now() + authentication::MIN_FAILED_LOGIN_DURATION;

    if !authentication::password_matches(user, password).await {
        tokio::time::sleep_until(deadline).await;
        errors.add("current_password", "Das Passwort ist falsch!");
    }
}

pub async fn update_profile(
    user: &User,
    data: &ProfileData,
    conf: &Options,
    editor_id: i64,
    db: &mut PgConnection,
) -> Result<(ProfileUpdate, Effects), CoreError> {
    let mut tx = db.begin().await?;

    let email_changed = email_changed(user, &data.email) && !email_pending(user, &data.email);
    let mut errors = validate_profile(data, user, conf, &mut *tx).await?;

    if email_changed && editor_id == user.user_id {
        check_current_password(&mut errors, user, &data.password).await;
    }

    errors.into_result()?;

    let options = settings::parse_user_options(&data.settings, &mut FieldErrors::new());
    let unconfirmed_email = if email_changed { Some(data.email.trim()) } else { None };

    let result = sqlx::query_as!(
        User,
        r#"
        UPDATE users
        SET
            username = $1,
            unconfirmed_email = COALESCE($2, unconfirmed_email),
            confirmation_token = CASE
                WHEN $2::text IS NOT NULL AND confirmed_at IS NOT NULL THEN NULL
                ELSE confirmation_token
            END,
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE user_id = $3
        RETURNING *
        "#,
        normalize_name(&data.username),
        unconfirmed_email,
        user.user_id
    )
    .fetch_one(&mut *tx)
    .await;

    let updated = match result {
        Ok(updated) => updated,

        Err(sqlx::Error::Database(err)) if err.constraint() == Some("users_username_idx") => {
            let mut errors = FieldErrors::new();
            errors.add("username", "Der Benutzername ist bereits vergeben!");
            return Err(CoreError::Validation(errors));
        }

        Err(e) => return Err(e.into()),
    };

    let keys = data.settings.keys().map(String::as_str).collect::<Vec<_>>();
    settings::save_user_options(user.user_id, &options, &keys, conf, &mut tx).await?;

    auditing::audit(&updated, Act::Update, Some(editor_id), &mut tx).await?;

    let mail_at = if email_changed {
        email_change_mail_at(user)
    } else {
        None
    };

    if email_changed {
        let run_at = mail_at
            .and_then(|at| TimeZone::UTC.to_timestamp(at.to_jiff()).ok())
            .map(|at| at.to_sqlx());

        let job = EmailChangeMailerJob { user_id: user.user_id };
        let opts = EnqueueOpts {
            run_at,
            dedup_key: None,
        };
        cf_jobs::enqueue(job, opts, &mut tx).await?;

        if let (Some(email), Some(new_email)) = (user.email.clone(), unconfirmed_email) {
            let notice = EmailChangeNoticeMailerJob {
                user_id: user.user_id,
                email,
                new_email: new_email.to_owned(),
            };

            cf_jobs::enqueue(notice, EnqueueOpts::default(), &mut tx).await?;
        }
    }

    tx.commit().await?;

    let mut effects = Effects::new().access_changed(Affected::Users(vec![user.user_id]));

    if updated.username != user.username {
        effects = effects.all_pages();
    }

    let update = if email_changed {
        ProfileUpdate::EmailChanged { mail_at }
    } else {
        ProfileUpdate::Updated
    };

    Ok((update, effects))
}

pub async fn create_email_change_token(user_id: i64, db: impl PgExecutor<'_>) -> Result<Option<String>, CoreError> {
    let (token, hashed) = generate_token();

    let rslt = sqlx::query!(
        r#"
        UPDATE users
        SET
            confirmation_token = $1,
            email_change_sent_at = NOW() AT TIME ZONE 'utc',
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE
            user_id = $2
            AND active
            AND NOT in_deletion
            AND confirmed_at IS NOT NULL
            AND unconfirmed_email IS NOT NULL
            AND (email_change_sent_at IS NULL
                 OR email_change_sent_at <= NOW() AT TIME ZONE 'utc' - make_interval(mins => $3))
        "#,
        hashed,
        user_id,
        EMAIL_CHANGE_INTERVAL_MINUTES
    )
    .execute(db)
    .await?;

    if rslt.rows_affected() > 0 {
        Ok(Some(token))
    } else {
        Ok(None)
    }
}

pub async fn discard_email_change(user_id: i64, editor_id: i64, db: &mut PgConnection) -> Result<Effects, CoreError> {
    let mut tx = db.begin().await?;

    let discarded = sqlx::query_as!(
        User,
        r#"
        UPDATE users
        SET
            unconfirmed_email = NULL,
            confirmation_token = NULL,
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE
            user_id = $1
            AND unconfirmed_email IS NOT NULL
            AND confirmed_at IS NOT NULL
        RETURNING *
        "#,
        user_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(user) = discarded else {
        return Ok(Effects::new());
    };

    auditing::audit(&user, Act::Update, Some(editor_id), &mut tx).await?;
    tx.commit().await?;

    Ok(Effects::new().access_changed(Affected::Users(vec![user_id])))
}

pub async fn confirm_email_change(
    token: &str,
    db: &mut PgConnection,
) -> Result<(EmailConfirmation, Effects), CoreError> {
    let token = hash_token(token);
    let mut tx = db.begin().await?;

    let result = sqlx::query_as!(
        User,
        r#"
        UPDATE users
        SET
            email = unconfirmed_email,
            unconfirmed_email = NULL,
            confirmation_token = NULL,
            email_change_sent_at = NULL,
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE
            confirmation_token = $1
            AND email_change_sent_at > NOW() AT TIME ZONE 'utc' - interval '24 hours'
            AND active
            AND NOT in_deletion
            AND confirmed_at IS NOT NULL
            AND unconfirmed_email IS NOT NULL
        RETURNING *
        "#,
        token
    )
    .fetch_optional(&mut *tx)
    .await;

    let user = match result {
        Ok(Some(user)) => user,
        Ok(None) => return Ok((EmailConfirmation::Invalid, Effects::new())),
        Err(sqlx::Error::Database(err)) if err.constraint() == Some("users_email_idx") => {
            return Ok((EmailConfirmation::Taken, Effects::new()));
        }
        Err(e) => return Err(e.into()),
    };

    auditing::audit(&user, Act::Update, Some(user.user_id), &mut tx).await?;
    tx.commit().await?;

    let effects = Effects::new().access_changed(Affected::Users(vec![user.user_id]));

    Ok((EmailConfirmation::Confirmed(user.user_id), effects))
}
