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

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::forums::Forum;
use cf_domains::messages::update::{self, Editor, UpdateOptions};
use cf_domains::policies::{CreateTag, Policy};
use cf_domains::settings::Options;
use cf_domains::threads::moderation;
use cf_domains::{AppState, accounts, tags};
use cf_web_base::form::Form;
use cf_web_base::message_targets::SplitTarget;
use tower_sessions::Session;

use crate::error::WebError;
use crate::message_input::MessageInput;
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::Ctx;
use crate::paths;
use crate::views::message::preview_html;
use crate::views::posting_form::{Authorship, PostingFormFields};

#[derive(Debug, Template, WebTemplate)]
#[template(path = "threads/split.html.j2")]
pub struct SplitTpl {
    ctx: Ctx,
    title: &'static str,
    posting: PostingFormFields,
    action_url: String,
    cancel_url: String,
    forums: Vec<Arc<Forum>>,
}

impl SplitTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.posting.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }

    fn forum_selected(&self, forum_id: &i64) -> bool {
        self.posting.form_data.forum_id == Some(*forum_id)
    }
}

fn split_targets(target: &SplitTarget) -> Vec<Arc<Forum>> {
    target
        .ctx
        .moderated_forums
        .iter()
        .filter(|forum| forum.r#type == target.forum.r#type)
        .cloned()
        .collect()
}

fn split_form(
    target: &SplitTarget,
    settings: &Options,
    form_data: MessageInput,
    errors: FieldErrors,
    unknown_tags: Vec<String>,
    preview: Option<String>,
) -> SplitTpl {
    let ctx = &target.ctx;
    let authorship = Authorship::Existing { editable: true };

    SplitTpl {
        title: "Thread teilen",
        posting: PostingFormFields::new(settings, authorship, form_data, errors, unknown_tags, preview),
        action_url: target.action_url("split"),
        cancel_url: target.message_url(),
        forums: split_targets(target),
        ctx: ctx.clone(),
    }
}

#[debug_handler(state = AppState)]
pub async fn split_confirm(target: SplitTarget) -> Result<Response, WebError> {
    let settings = target.settings.clone();
    let mut form_data = MessageInput::for_edit(&target.ctx, target.message());
    form_data.forum_id = Some(target.thread.forum_id);

    Ok(split_form(&target, &settings, form_data, FieldErrors::new(), Vec::new(), None).into_response())
}

#[debug_handler(state = AppState)]
pub async fn split(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    ClientIp(ip): ClientIp,
    target: SplitTarget,
    Form(data): Form<MessageInput>,
) -> Result<Response, WebError> {
    if !data.website.is_empty() {
        tracing::info!(form = "split_thread", reason = "honeypot", %ip, "spam rejected");
        return Ok(Redirect::to(&target.message_url()).into_response());
    }

    let ctx = &target.ctx;
    let message = target.message();
    let settings = target.settings.clone();
    let create_tags = CreateTag::new(ctx.actor()).allowed();
    let input = data.to_edited_message(message, true);

    let tags = tags::resolve(&input.tags, &state.pool).await?;
    let mut errors =
        update::validate(&input, message, &tags, &settings, create_tags, &mut *state.pool.acquire().await?).await?;

    let to = match split_targets(&target)
        .into_iter()
        .find(|f| Some(f.forum_id) == data.forum_id)
    {
        Some(forum) if errors.is_empty() => forum,
        forum => {
            if forum.is_none() {
                errors.add("forum_id", "Bitte ein Forum wählen.");
            }

            let form = split_form(&target, &settings, data, errors, tags.unknown.clone(), None);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }
    };

    let mentions = accounts::resolve_mentions(&input.content, &state.pool).await?;

    if data.preview {
        let preview = preview_html(ctx, &input.content, &mentions);
        return Ok(split_form(&target, &settings, data, errors, Vec::new(), Some(preview)).into_response());
    }

    let editor = Editor {
        user_id: ctx.user_id(),
        name: match ctx.current_user.as_deref() {
            Some(user) => user.username.clone(),
            None => message.author.clone(),
        },
        change_author: true,
    };

    let opts = UpdateOptions {
        create_tags,
        delete_versions: false,
        settings: &settings,
    };

    let message_id = target.mid;
    let request = moderation::SplitRequest {
        input: &input,
        tags: &tags,
        mentions: &mentions,
        editor: &editor,
        opts,
        to: &to,
        user_id: user.user_id,
    };

    let split = moderation::split_message(target.message_ref(), request, &mut *state.pool.acquire().await?).await;

    let (new_thread, effects) = match split {
        Ok(split) => split,

        Err(CoreError::Validation(errors)) => {
            let form = split_form(&target, &settings, data, errors, tags.unknown.clone(), None);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    effects.apply(&state).await;

    session.insert("flash", "Der Thread wurde geteilt.").await?;

    let url = paths::message_url(ctx, Some(&to), &new_thread, message_id);

    Ok(Redirect::to(&url).into_response())
}
