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

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::AppState;
use cf_domains::messages::{deletion, no_answer};
use cf_domains::moderation_queue::{self, Reason, ReportInput};
use cf_domains::policies::{ModerateMessage, Policy};
use cf_domains::threads::moderation::offers_no_archive;
use cf_web_base::form::Form;
use cf_web_base::message_targets::{FlagTarget, MessageTarget, ModerateOpenTarget, ModerateTarget};
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers;
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::Ctx;
use crate::return_url::ReturnTo;
use crate::spam::{self, FormCheck};

#[derive(Debug, Default, Deserialize)]
pub struct ReasonForm {
    #[serde(default)]
    reason: String,
    #[serde(default, deserialize_with = "detrim::string")]
    custom_reason: String,
    #[serde(default)]
    no_archive: Vec<String>,
}

impl ReasonForm {
    fn wants_no_archive(&self) -> bool {
        self.no_archive.iter().any(|value| value == "yes")
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "messages/moderate.html.j2")]
pub struct ModerateTpl {
    ctx: Ctx,
    title: String,
    details: &'static str,
    submit_label: &'static str,
    action_url: String,
    cancel_url: String,
    reasons: [Reason; 5],
    offer_no_archive: bool,
    input: ReasonForm,
    errors: FieldErrors,
}

fn offer_no_archive<C>(target: &MessageTarget<C>) -> bool {
    offers_no_archive(&target.thread, target.message())
}

fn no_archive<C>(target: &MessageTarget<C>, form: &ReasonForm) -> bool {
    form.wants_no_archive() && offer_no_archive(target)
}

impl ModerateTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }
}

fn delete_form(target: &ModerateTarget, input: ReasonForm, errors: FieldErrors) -> ModerateTpl {
    ModerateTpl {
        title: format!("Beitrag „{}“ löschen", target.message().subject),
        details: "Der Beitrag und alle Antworten darauf werden gelöscht. Ein öffentlicher Grund wird am Beitrag \
                  angezeigt.",
        submit_label: "Beitrag löschen",
        action_url: target.action_url("delete"),
        cancel_url: target.message_url(),
        reasons: Reason::PUBLIC,
        offer_no_archive: offer_no_archive(target),
        ctx: target.ctx.clone(),
        input,
        errors,
    }
}

fn no_answer_form(target: &ModerateOpenTarget, input: ReasonForm, errors: FieldErrors) -> ModerateTpl {
    ModerateTpl {
        title: format!("Antworten auf „{}“ verbieten", target.message().subject),
        details: "Auf den Beitrag und alle Antworten darauf kann nicht mehr geantwortet werden. Ein öffentlicher \
                  Grund wird am Beitrag angezeigt.",
        submit_label: "Antworten verbieten",
        action_url: target.action_url("no-answer"),
        cancel_url: target.message_url(),
        reasons: Reason::PUBLIC,
        offer_no_archive: offer_no_archive(target),
        ctx: target.ctx.clone(),
        input,
        errors,
    }
}

fn public_reason(form: &ReasonForm) -> Result<Option<&str>, FieldErrors> {
    moderation_queue::public_reason(&form.reason, &form.custom_reason)
}

#[debug_handler(state = AppState)]
pub async fn delete_confirm(target: ModerateTarget) -> Result<Response, WebError> {
    Ok(delete_form(&target, ReasonForm::default(), FieldErrors::new()).into_response())
}

#[debug_handler(state = AppState)]
pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: ModerateTarget,
    Form(form): Form<ReasonForm>,
) -> Result<Response, WebError> {
    let reason = match public_reason(&form) {
        Ok(reason) => reason,
        Err(errors) => {
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, delete_form(&target, form, errors)).into_response());
        }
    };

    ModerateMessage::new(target.ctx.actor(), &target.forum, reason.is_some()).check()?;

    let url = if reason.is_some() {
        target.message_url()
    } else {
        target.url_without_message()
    };

    let mut conn = state.pool.acquire().await?;
    deletion::delete(target.message_ref(), reason, no_archive(&target, &form), user.user_id, &mut conn)
        .await?
        .apply(&state)
        .await;

    helpers::flash_or_json(&session, &headers, "Der Beitrag wurde gelöscht.", &url).await
}

#[debug_handler(state = AppState)]
pub async fn no_answer_confirm(target: ModerateOpenTarget) -> Result<Response, WebError> {
    Ok(no_answer_form(&target, ReasonForm::default(), FieldErrors::new()).into_response())
}

#[debug_handler(state = AppState)]
pub async fn no_answer(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: ModerateOpenTarget,
    Form(form): Form<ReasonForm>,
) -> Result<Response, WebError> {
    let reason = match public_reason(&form) {
        Ok(reason) => reason,
        Err(errors) => {
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, no_answer_form(&target, form, errors)).into_response());
        }
    };

    ModerateMessage::new(target.ctx.actor(), &target.forum, reason.is_some()).check()?;

    let mut conn = state.pool.acquire().await?;
    no_answer::forbid(target.message_ref(), reason, no_archive(&target, &form), user.user_id, &mut conn)
        .await?
        .apply(&state)
        .await;

    helpers::flash_or_json(&session, &headers, "Antworten auf den Beitrag wurden verboten.", &target.message_url())
        .await
}

#[debug_handler(state = AppState)]
pub async fn answer(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: ModerateOpenTarget,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    no_answer::allow(target.message_ref(), user.user_id, &mut conn)
        .await?
        .apply(&state)
        .await;

    let url = target.back_url(&headers, params.return_to.as_deref());

    helpers::flash_or_json(&session, &headers, "Antworten auf den Beitrag sind wieder erlaubt.", &url).await
}

#[debug_handler(state = AppState)]
pub async fn restore(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: ModerateTarget,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;

    deletion::restore(target.message_ref(), user.user_id, &mut conn)
        .await?
        .apply(&state)
        .await;

    let url = target.back_url(&headers, params.return_to.as_deref());

    helpers::flash_or_json(&session, &headers, "Der Beitrag wurde wiederhergestellt.", &url).await
}

#[derive(Debug, Default, Deserialize)]
pub struct FlagForm {
    #[serde(default)]
    reason: String,
    #[serde(default, deserialize_with = "detrim::string")]
    duplicate_url: String,
    #[serde(default, deserialize_with = "detrim::string")]
    custom_reason: String,
    #[serde(default)]
    website: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "messages/flag.html.j2")]
pub struct FlagTpl {
    ctx: Ctx,
    title: String,
    reasons: [Reason; 6],
    action_url: String,
    cancel_url: String,
    input: ReportInput,
    errors: FieldErrors,
    max_length: i64,
    max_url_length: usize,
}

impl FlagTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }
}

impl From<FlagForm> for ReportInput {
    fn from(form: FlagForm) -> Self {
        ReportInput {
            reason: form.reason,
            duplicate_url: form.duplicate_url,
            custom_reason: form.custom_reason,
        }
    }
}

fn flag_form(target: &FlagTarget, input: ReportInput, errors: FieldErrors) -> FlagTpl {
    let message = target.message();

    FlagTpl {
        title: format!("Beitrag „{}“ von {} melden", message.subject, message.author),
        reasons: Reason::ALL,
        action_url: target.action_url("flag"),
        cancel_url: target.message_url(),
        max_length: target.ctx.settings.max_message_length.unwrap_or_default(),
        max_url_length: moderation_queue::MAX_URL_LENGTH,
        ctx: target.ctx.clone(),
        input,
        errors,
    }
}

#[debug_handler(state = AppState)]
pub async fn flag_confirm(target: FlagTarget, cookies: Cookies) -> Result<Response, WebError> {
    spam::FLAG.start_at(&cookies, &target.ctx.config, &target.action_url("flag"));

    Ok(flag_form(&target, ReportInput::default(), FieldErrors::new()).into_response())
}

#[debug_handler(state = AppState)]
pub async fn flag(
    State(state): State<AppState>,
    session: Session,
    cookies: Cookies,
    ClientIp(ip): ClientIp,
    target: FlagTarget,
    Form(form): Form<FlagForm>,
) -> Result<Response, WebError> {
    match spam::FLAG.verify(&cookies, &target.ctx.config, &form.website, ip) {
        FormCheck::Valid => {}

        FormCheck::Expired => {
            spam::FLAG.start_at(&cookies, &target.ctx.config, &target.action_url("flag"));

            return Ok((StatusCode::UNPROCESSABLE_ENTITY, flag_form(&target, form.into(), spam::expired_errors()))
                .into_response());
        }

        FormCheck::Rejected(_) => return Ok(Redirect::to(&target.message_url()).into_response()),
    }

    if let Err(retry_after) = helpers::hit_flag_limit(&state, &target.ctx, ip).await {
        tracing::info!(%ip, "flag limit exceeded");
        return Err(WebError::TooManyRequests(retry_after));
    }

    let input = ReportInput::from(form);
    let max_length = target.ctx.settings.max_message_length.unwrap_or_default().max(0) as usize;
    let mut conn = state.pool.acquire().await?;

    match moderation_queue::report(target.message(), &input, max_length, &mut conn).await {
        Ok(_) => {}

        Err(CoreError::Validation(errors)) => {
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, flag_form(&target, input, errors)).into_response());
        }

        Err(err) => return Err(err.into()),
    }

    session
        .insert("flash", "Der Beitrag wurde erfolgreich gemeldet.")
        .await?;

    Ok(Redirect::to(&target.message_url()).into_response())
}
