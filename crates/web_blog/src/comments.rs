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
use axum::extract::{FromRequestParts, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::forums::Forum;
use cf_domains::messages::create::{self, CreateOptions};
use cf_domains::messages::update::{self, Editor, UpdateOptions};
use cf_domains::messages::{Message, MessageRef};
use cf_domains::policies::{AnswerMessage, CreateTag, EditMessage, ModerateForum, Policy};
use cf_domains::settings::QuoteByDefault;
use cf_domains::threads::Thread;
use cf_domains::{AppState, accounts, tags};
use cf_web_base::form::Form;
use cf_web_base::identity;
use cf_web_base::message_input::MessageInput;
use cf_web_base::middlewares::client_ip::ClientIp;
use cf_web_base::middlewares::thread_slug::{MessageId, ThreadSlug};
use cf_web_base::spam::{self, FormCheck};
use cf_web_base::views::posting_form::{Authorship, PostingFormFields};
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::hit_post_limit;
use crate::middlewares::context::Ctx;
use crate::thread_queries::base_query;
use crate::views::message::{PostingBuilder, preview_html};
use crate::views::subnav::NavLink;
use crate::{blog, paths, robots};

#[derive(Debug, Deserialize)]
pub struct NewParams {
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub with_quote: Option<bool>,
}

#[derive(Template, WebTemplate)]
#[template(path = "blog/comment.html.j2")]
struct CommentTpl {
    ctx: Ctx,
    forum: Arc<Forum>,
    view_all: Option<NavLink>,
    title: String,
    posting: PostingFormFields,
    action_url: String,
    cancel_url: String,
    parent: Option<String>,
}

impl CommentTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.posting.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }
}

pub struct Target {
    ctx: Ctx,
    forum: Arc<Forum>,
    thread: Thread,
    mid: i64,
}

impl FromRequestParts<AppState> for Target {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let ctx = Ctx::from_request_parts(parts, state).await?;
        let ThreadSlug(slug) = ThreadSlug::from_request_parts(parts, state).await?;
        let MessageId(mid) = MessageId::from_request_parts(parts, state).await?;
        let forum = blog::blog_forum(&ctx)?;

        let thread = base_query(&ctx)
            .slug(slug)
            .message_id(mid)
            .hide_invisible(false)
            .with_messages(true)
            .with_tags(true)
            .fetch_optional(&state.pool)
            .await?
            .ok_or(WebError::NotFound)?;

        if !thread.messages.iter().any(|m| m.message_id == mid) {
            return Err(WebError::NotFound);
        }

        Ok(Self {
            ctx,
            forum,
            thread,
            mid,
        })
    }
}

impl Target {
    fn message(&self) -> &Message {
        self.thread
            .messages
            .iter()
            .find(|m| m.message_id == self.mid)
            .expect("message is part of the thread")
    }

    fn message_ref(&self) -> MessageRef<'_> {
        MessageRef {
            forum: &self.forum,
            thread: &self.thread,
            message: self.message(),
        }
    }

    fn action_url(&self, action: &str) -> String {
        paths::blog_message_action_url(&self.ctx, &self.forum, &self.thread, self.mid, action)
    }

    fn comment_url(&self, message_id: i64) -> String {
        paths::blog_comment_url(&self.ctx, &self.forum, &self.thread, message_id)
    }

    fn check_answer(&self) -> Result<(), WebError> {
        AnswerMessage::new(self.ctx.actor(), &self.forum, &self.thread, self.message()).check()?;
        Ok(())
    }

    fn check_edit(&self) -> Result<(), WebError> {
        EditMessage::new(self.ctx.actor(), &self.forum, &self.thread, self.message(), &self.ctx.settings).check()?;
        Ok(())
    }

    fn render(&self, title: String, action: &str, posting: PostingFormFields) -> CommentTpl {
        let ctx = &self.ctx;
        let cancel_url = self.comment_url(self.mid);

        let parent = if action == "new" && posting.preview.is_none() {
            let root = self.thread.root().unwrap_or(self.message());
            let builder = PostingBuilder::new(ctx, &self.thread, root, self.mid, &cancel_url).without_controls();
            Some(builder.posting(self.message(), None, 2, false).to_string())
        } else {
            None
        };

        CommentTpl {
            posting,
            action_url: self.action_url(action),
            ctx: ctx.clone(),
            forum: self.forum.clone(),
            view_all: None,
            title,
            cancel_url,
            parent,
        }
    }

    fn answer_form(
        &self,
        form_data: MessageInput,
        errors: FieldErrors,
        unknown_tags: Vec<String>,
        preview: Option<String>,
    ) -> CommentTpl {
        let message = self.message();
        let title = if message.parent_id.is_none() {
            format!("Kommentar zu „{}“ verfassen", message.subject)
        } else {
            format!("Antwort auf „{}“ verfassen", message.subject)
        };

        let posting = PostingFormFields::new(
            &self.ctx.settings,
            Authorship::New(&self.ctx),
            form_data,
            errors,
            unknown_tags,
            preview,
        );

        self.render(title, "new", posting)
    }

    fn edit_form(
        &self,
        form_data: MessageInput,
        errors: FieldErrors,
        unknown_tags: Vec<String>,
        preview: Option<String>,
    ) -> CommentTpl {
        let authorship = Authorship::Existing {
            editable: ModerateForum::new(self.ctx.actor(), &self.forum).allowed(),
        };

        let posting = PostingFormFields::new(&self.ctx.settings, authorship, form_data, errors, unknown_tags, preview);

        self.render("Kommentar bearbeiten".to_owned(), "edit", posting)
    }
}

#[debug_handler(state = AppState)]
pub async fn new(cookies: Cookies, target: Target, Query(params): Query<NewParams>) -> Result<Response, WebError> {
    target.check_answer()?;

    let ctx = &target.ctx;
    let with_quote = params
        .with_quote
        .unwrap_or(ctx.settings.quote_by_default == Some(QuoteByDefault::Yes));

    spam::NEW_ANSWER.start_at(&cookies, &ctx.config, &target.action_url("new"));
    let form_data = MessageInput::for_answer(ctx, &cookies, target.message(), with_quote);

    Ok((robots::NOINDEX, target.answer_form(form_data, FieldErrors::new(), Vec::new(), None)).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    session: Session,
    cookies: Cookies,
    ClientIp(ip): ClientIp,
    target: Target,
    Form(data): Form<MessageInput>,
) -> Result<Response, WebError> {
    target.check_answer()?;

    let ctx = &target.ctx;
    let parent_url = target.comment_url(target.mid);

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

            let form = target.answer_form(data, errors, Vec::new(), None);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        FormCheck::Rejected(reason) => {
            spam::NEW_ANSWER.log_rejection(reason, ip);
            return Ok(Redirect::to(&parent_url).into_response());
        }
    }

    let settings = &ctx.settings;
    let create_tags = CreateTag::new(ctx.actor()).allowed();
    let uuid = identity::anonymous_uuid(ctx);
    let input = data.to_new_message(ctx, uuid.clone());

    let tags = tags::resolve(&input.tags, &state.pool).await?;
    let errors = create::validate(&input, &tags, settings, create_tags, &mut *state.pool.acquire().await?).await?;

    if !errors.is_empty() {
        let form = target.answer_form(data, errors, tags.unknown.clone(), None);
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
    }

    let mentions = accounts::resolve_mentions(&input.content, &state.pool).await?;

    if data.preview {
        let preview = preview_html(ctx, &input.content, &mentions);
        return Ok(target
            .answer_form(data, errors, Vec::new(), Some(preview))
            .into_response());
    }

    if let Err(retry_after) = hit_post_limit(&state, ctx, ip).await {
        tracing::info!(%ip, "comment creation limit exceeded");
        return Err(WebError::TooManyRequests(retry_after));
    }

    let opts = CreateOptions {
        create_tags,
        autosubscribe: settings.autosubscribe_on_post.unwrap_or_default(),
        settings,
    };

    let mut conn = state.pool.acquire().await?;

    let created = create::create_answer(target.message_ref(), &input, &tags, &mentions, opts, &mut conn).await;
    let (message_id, effects) = match created {
        Ok(created) => created,

        Err(CoreError::Validation(errors)) => {
            let form = target.answer_form(data, errors, tags.unknown.clone(), None);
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

    session.insert("flash", "Kommentar erfolgreich gespeichert.").await?;

    Ok(Redirect::to(&target.comment_url(message_id)).into_response())
}

#[debug_handler(state = AppState)]
pub async fn edit(target: Target) -> Result<Response, WebError> {
    target.check_edit()?;

    let form_data = MessageInput::for_edit(&target.ctx, target.message());

    Ok(target
        .edit_form(form_data, FieldErrors::new(), Vec::new(), None)
        .into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    session: Session,
    ClientIp(ip): ClientIp,
    target: Target,
    Form(data): Form<MessageInput>,
) -> Result<Response, WebError> {
    target.check_edit()?;

    let comment_url = target.comment_url(target.mid);

    if !data.website.is_empty() {
        tracing::info!(form = "edit_comment", reason = "honeypot", %ip, "spam rejected");
        return Ok(Redirect::to(&comment_url).into_response());
    }

    let ctx = &target.ctx;
    let message = target.message();
    let settings = &ctx.settings;
    let create_tags = CreateTag::new(ctx.actor()).allowed();
    let change_author = ModerateForum::new(ctx.actor(), &target.forum).allowed();

    let mut input = data.to_edited_message(message, change_author);
    input.problematic_site = message.problematic_site.clone().unwrap_or_default();

    let tags = tags::resolve(&input.tags, &state.pool).await?;
    let errors =
        update::validate(&input, message, &tags, settings, create_tags, &mut *state.pool.acquire().await?).await?;

    if !errors.is_empty() {
        let form = target.edit_form(data, errors, tags.unknown.clone(), None);
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
    }

    let mentions = accounts::resolve_mentions(&input.content, &state.pool).await?;

    if data.preview {
        let preview = preview_html(ctx, &input.content, &mentions);
        return Ok(target
            .edit_form(data, errors, Vec::new(), Some(preview))
            .into_response());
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
        delete_versions: false,
        settings,
    };

    let mut conn = state.pool.acquire().await?;

    match update::update_message(target.message_ref(), &input, &tags, &mentions, &editor, opts, &mut conn).await {
        Ok(effects) => effects.apply(&state).await,

        Err(CoreError::Validation(errors)) => {
            let form = target.edit_form(data, errors, tags.unknown.clone(), None);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    }

    session.insert("flash", "Kommentar erfolgreich gespeichert.").await?;

    Ok(Redirect::to(&comment_url).into_response())
}
