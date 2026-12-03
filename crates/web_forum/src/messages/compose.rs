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
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::messages::MessageRef;
use cf_domains::messages::create::{self, CreateOptions};
use cf_domains::messages::update::{self, Editor, UpdateOptions};
use cf_domains::policies::{CreateTag, ModerateForum, Policy};
use cf_domains::settings::{Options, QuoteByDefault};
use cf_domains::{AppState, accounts, tags};
use cf_web_base::form::Form;
use cf_web_base::message_targets::{AnswerTarget, EditTarget, RetagTarget};
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::hit_post_limit;
use crate::message_input::{MessageInput, normalize_tags};
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::{Ctx, user_settings};
use crate::spam::{self, FormCheck};
use crate::views::message::{PostingBuilder, preview_html};
use crate::views::posting_form::{Authorship, PostingFormFields, TagInputs};
use crate::{identity, paths, robots};

#[derive(Debug, Deserialize)]
pub struct NewParams {
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub with_quote: Option<bool>,
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "messages/new.html.j2")]
pub struct NewAnswerTpl {
    ctx: Ctx,
    thread_id: i64,
    title: &'static str,
    posting: PostingFormFields,
    action_url: String,
    cancel_url: String,
    parent: Option<String>,
}

impl NewAnswerTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.posting.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }
}

#[debug_handler(state = AppState)]
pub async fn new(
    cookies: Cookies,
    target: AnswerTarget,
    Query(params): Query<NewParams>,
) -> Result<Response, WebError> {
    let ctx = &target.ctx;
    let with_quote = params
        .with_quote
        .unwrap_or(ctx.settings.quote_by_default == Some(QuoteByDefault::Yes));

    spam::NEW_ANSWER.start_at(&cookies, &ctx.config, &target.action_url("new"));
    let form_data = MessageInput::for_answer(ctx, &cookies, target.message(), with_quote);

    Ok((robots::NOINDEX, answer_form(&target, &ctx.settings, form_data, FieldErrors::new(), Vec::new(), None))
        .into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    session: Session,
    cookies: Cookies,
    ClientIp(ip): ClientIp,
    target: AnswerTarget,
    Form(data): Form<MessageInput>,
) -> Result<Response, WebError> {
    let ctx = &target.ctx;
    let parent_url = target.message_url();

    if !data.website.is_empty() {
        spam::NEW_ANSWER.log_rejection("honeypot", ip);
        return Ok(Redirect::to(&parent_url).into_response());
    }

    match spam::NEW_ANSWER.check(&cookies, &ctx.config) {
        FormCheck::Valid => {}

        FormCheck::Expired => {
            spam::NEW_ANSWER.start_at(&cookies, &ctx.config, &target.action_url("new"));

            let mut errors = FieldErrors::new();
            errors.add("form", spam::EXPIRED_MESSAGE);

            return Ok((
                StatusCode::UNPROCESSABLE_ENTITY,
                answer_form(&target, &ctx.settings, data, errors, Vec::new(), None),
            )
                .into_response());
        }

        FormCheck::Rejected(reason) => {
            spam::NEW_ANSWER.log_rejection(reason, ip);
            return Ok(Redirect::to(&parent_url).into_response());
        }
    }

    let settings = user_settings(&state, ctx.current_user.as_deref(), Some(&target.forum));
    let create_tags = CreateTag::new(ctx.actor()).allowed();
    let uuid = identity::anonymous_uuid(ctx);
    let input = data.to_new_message(ctx, uuid.clone());

    let tags = tags::resolve(&input.tags, &state.pool).await?;
    let errors = create::validate(&input, &tags, &settings, create_tags, &mut *state.pool.acquire().await?).await?;

    if !errors.is_empty() {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            answer_form(&target, &settings, data, errors, tags.unknown.clone(), None),
        )
            .into_response());
    }

    let mentions = accounts::resolve_mentions(&input.content, &state.pool).await?;

    if data.preview {
        let preview = preview_html(ctx, &input.content, &mentions);
        return Ok(answer_form(&target, &settings, data, errors, Vec::new(), Some(preview)).into_response());
    }

    if let Err(retry_after) = hit_post_limit(&state, ctx, ip).await {
        tracing::info!(%ip, "answer creation limit exceeded");
        return Err(WebError::TooManyRequests(retry_after));
    }

    let opts = CreateOptions {
        create_tags,
        autosubscribe: settings.autosubscribe_on_post.unwrap_or_default(),
        settings: &settings,
    };

    let parent = MessageRef {
        forum: &target.forum,
        thread: &target.thread,
        message: target.message(),
    };

    let mut conn = state.pool.acquire().await?;

    let (message_id, effects) = match create::create_answer(parent, &input, &tags, &mentions, opts, &mut conn).await {
        Ok(created) => created,

        Err(CoreError::Validation(errors)) => {
            let form = answer_form(&target, &settings, data, errors, tags.unknown.clone(), None);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    effects.apply(&state).await;

    if data.save_identity
        && let Some(uuid) = &uuid
    {
        identity::save(&cookies, &ctx.config, uuid, &data);
    }

    session.insert("flash", "Beitrag erfolgreich gespeichert.").await?;

    Ok(Redirect::to(&paths::message_url(ctx, Some(&target.forum), &target.thread, message_id)).into_response())
}

fn answer_form(
    target: &AnswerTarget,
    settings: &Options,
    form_data: MessageInput,
    errors: FieldErrors,
    unknown_tags: Vec<String>,
    preview: Option<String>,
) -> NewAnswerTpl {
    let ctx = &target.ctx;
    let cancel_url = target.message_url();

    let parent = if preview.is_none() {
        let root = target.thread.root().unwrap_or(target.message());
        let builder = PostingBuilder::new(ctx, &target.thread, root, target.mid, &cancel_url).without_controls();
        Some(builder.posting(target.message(), None, 2, false).to_string())
    } else {
        None
    };

    NewAnswerTpl {
        title: "Antwort verfassen",
        posting: PostingFormFields::new(settings, Authorship::New(ctx), form_data, errors, unknown_tags, preview),
        action_url: target.action_url("new"),
        thread_id: target.thread.thread_id,
        cancel_url,
        parent,
        ctx: ctx.clone(),
    }
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "messages/retag.html.j2")]
pub struct RetagTpl {
    ctx: Ctx,
    title: String,
    action_url: String,
    cancel_url: String,
    tags: TagInputs,
    errors: FieldErrors,
}

impl RetagTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct RetagForm {
    #[serde(default)]
    tags: Vec<String>,
}

fn retag_form(
    target: &RetagTarget,
    settings: &Options,
    tags: &[String],
    unknown_tags: Vec<String>,
    errors: FieldErrors,
) -> RetagTpl {
    RetagTpl {
        title: format!("Tags neu vergeben: „{}“", target.message().subject),
        action_url: target.action_url("retag"),
        cancel_url: target.message_url(),
        ctx: target.ctx.clone(),
        tags: TagInputs::new(settings, tags, unknown_tags),
        errors,
    }
}

#[debug_handler(state = AppState)]
pub async fn edit_tags(State(state): State<AppState>, target: RetagTarget) -> Result<Response, WebError> {
    let settings = user_settings(&state, target.ctx.current_user.as_deref(), Some(&target.forum));
    let tags = target
        .message()
        .tags
        .iter()
        .map(|tag| tag.tag_name.clone())
        .collect::<Vec<_>>();

    Ok(retag_form(&target, &settings, &tags, Vec::new(), FieldErrors::new()).into_response())
}

#[debug_handler(state = AppState)]
pub async fn retag(
    State(state): State<AppState>,
    session: Session,
    target: RetagTarget,
    Form(data): Form<RetagForm>,
) -> Result<Response, WebError> {
    let ctx = &target.ctx;
    let settings = user_settings(&state, ctx.current_user.as_deref(), Some(&target.forum));
    let create_tags = CreateTag::new(ctx.actor()).allowed();
    let names = normalize_tags(&data.tags);

    let tags = tags::resolve(&names, &state.pool).await?;
    let mut conn = state.pool.acquire().await?;
    let retagged =
        create::retag(target.message_ref(), &names, &tags, create_tags, &settings, ctx.user_id(), &mut conn).await;

    match retagged {
        Ok(effects) => effects.apply(&state).await,

        Err(CoreError::Validation(errors)) => {
            let form = retag_form(&target, &settings, &data.tags, tags.unknown.clone(), errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    }

    session.insert("flash", "Die Tags wurden neu vergeben.").await?;

    Ok(Redirect::to(&target.message_url()).into_response())
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "messages/edit.html.j2")]
pub struct EditTpl {
    ctx: Ctx,
    title: &'static str,
    posting: PostingFormFields,
    action_url: String,
    cancel_url: String,
    may_delete_versions: bool,
}

impl EditTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.posting.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }
}

fn edit_form(
    target: &EditTarget,
    settings: &Options,
    form_data: MessageInput,
    errors: FieldErrors,
    unknown_tags: Vec<String>,
    preview: Option<String>,
) -> EditTpl {
    let ctx = &target.ctx;
    let authorship = Authorship::Existing {
        editable: ModerateForum::new(ctx.actor(), &target.forum).allowed(),
    };

    EditTpl {
        title: "Beitrag bearbeiten",
        posting: PostingFormFields::new(settings, authorship, form_data, errors, unknown_tags, preview),
        action_url: target.action_url("edit"),
        cancel_url: target.message_url(),
        may_delete_versions: ctx.actor().admin(),
        ctx: ctx.clone(),
    }
}

#[debug_handler(state = AppState)]
pub async fn edit(State(state): State<AppState>, target: EditTarget) -> Result<Response, WebError> {
    let settings = user_settings(&state, target.ctx.current_user.as_deref(), Some(&target.forum));
    let form_data = MessageInput::for_edit(&target.ctx, target.message());

    Ok(edit_form(&target, &settings, form_data, FieldErrors::new(), Vec::new(), None).into_response())
}

#[debug_handler(state = AppState)]
pub async fn update(
    State(state): State<AppState>,
    session: Session,
    ClientIp(ip): ClientIp,
    target: EditTarget,
    Form(data): Form<MessageInput>,
) -> Result<Response, WebError> {
    if !data.website.is_empty() {
        tracing::info!(form = "edit_message", reason = "honeypot", %ip, "spam rejected");
        return Ok(Redirect::to(&target.message_url()).into_response());
    }

    let ctx = &target.ctx;
    let message = target.message();
    let settings = user_settings(&state, ctx.current_user.as_deref(), Some(&target.forum));
    let create_tags = CreateTag::new(ctx.actor()).allowed();
    let change_author = ModerateForum::new(ctx.actor(), &target.forum).allowed();
    let input = data.to_edited_message(message, change_author);

    let tags = tags::resolve(&input.tags, &state.pool).await?;
    let errors =
        update::validate(&input, message, &tags, &settings, create_tags, &mut *state.pool.acquire().await?).await?;

    if !errors.is_empty() {
        let form = edit_form(&target, &settings, data, errors, tags.unknown.clone(), None);
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
    }

    let mentions = accounts::resolve_mentions(&input.content, &state.pool).await?;

    if data.preview {
        let preview = preview_html(ctx, &input.content, &mentions);
        return Ok(edit_form(&target, &settings, data, errors, Vec::new(), Some(preview)).into_response());
    }

    let editor = Editor {
        user_id: ctx.user_id(),
        name: match ctx.current_user.as_deref() {
            Some(user) => user.username.clone(),
            None => message.author.clone(),
        },
        change_author,
    };

    let opts = UpdateOptions {
        create_tags,
        delete_versions: ctx.actor().admin() && data.delete_previous_versions,
        settings: &settings,
    };

    let mut conn = state.pool.acquire().await?;

    match update::update_message(target.message_ref(), &input, &tags, &mentions, &editor, opts, &mut conn).await {
        Ok(effects) => effects.apply(&state).await,

        Err(CoreError::Validation(errors)) => {
            let form = edit_form(&target, &settings, data, errors, tags.unknown.clone(), None);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    }

    session.insert("flash", "Beitrag erfolgreich gespeichert.").await?;

    Ok(Redirect::to(&target.message_url()).into_response())
}
