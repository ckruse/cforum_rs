use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{FromRequestParts, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Redirect, Response};
use axum_extra::extract::Form as HtmlForm;
use cf_core::validations::FieldErrors;
use cf_domains::forums::Forum;
use cf_domains::messages::Message;
use cf_domains::messages::create::{self, CreateOptions};
use cf_domains::policies::{AnswerMessage, CreateTag, Policy};
use cf_domains::search::IndexMessageJob;
use cf_domains::settings::{Options, QuoteByDefault};
use cf_domains::threads::Thread;
use cf_domains::{AppState, accounts, tags};
use cf_jobs::EnqueueOpts;
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, DEFAULT_MAX_TAGS, hit_post_limit};
use crate::jobs::messages::NotifyNewMessageJob;
use crate::message_input::MessageInput;
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::{Ctx, user_settings};
use crate::middlewares::thread_slug::{MessageId, ThreadSlug};
use crate::spam::{self, FormCheck};
use crate::thread_queries::base_query;
use crate::views::message::{PostingBuilder, preview_html};
use crate::{identity, paths};

#[derive(Debug, Deserialize)]
pub struct NewParams {
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub with_quote: Option<bool>,
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "messages/new.html.j2")]
pub struct NewAnswerTpl {
    ctx: Ctx,
    title: &'static str,
    form_data: MessageInput,
    errors: FieldErrors,
    tag_inputs: Vec<(usize, String)>,
    unknown_tags: Vec<String>,
    preview: Option<String>,
    show_author: bool,
    max_length: i64,
    anonymous: bool,
    action_url: String,
    cancel_url: String,
    parent: Option<String>,
}

impl NewAnswerTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }

    fn tag_unknown(&self, value: &str) -> bool {
        self.unknown_tags.contains(&value.trim().to_lowercase())
    }

    fn preview_author(&self) -> &str {
        match self.ctx.current_user.as_deref() {
            Some(user) => &user.username,
            None => &self.form_data.author,
        }
    }
}

pub struct Target {
    thread: Thread,
    forum: Forum,
    mid: i64,
}

impl Target {
    fn parent(&self) -> &Message {
        self.thread
            .messages
            .iter()
            .find(|m| m.message_id == self.mid)
            .expect("parent is part of the thread")
    }

    fn form_url(&self, ctx: &Ctx) -> String {
        paths::message_action_url(&ctx.config, &ctx.url_flags, Some(&self.forum), &self.thread, self.mid, "new")
    }
}

impl FromRequestParts<AppState> for Target {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let ctx = Ctx::from_request_parts(parts, state).await?;
        let ThreadSlug(slug) = ThreadSlug::from_request_parts(parts, state).await?;
        let MessageId(mid) = MessageId::from_request_parts(parts, state).await?;

        let thread = base_query(&ctx)
            .slug(slug)
            .message_id(mid)
            .with_tags(true)
            .fetch_optional(&state.pool)
            .await?
            .ok_or(WebError::NotFound)?;

        let forum = helpers::thread_forum(&ctx, &thread).ok_or(WebError::NotFound)?.clone();
        let target = Target { thread, forum, mid };

        let parent = target
            .thread
            .messages
            .iter()
            .find(|m| m.message_id == mid)
            .ok_or(WebError::NotFound)?;

        AnswerMessage::new(ctx.actor(), &target.forum, &target.thread, parent).check()?;

        Ok(target)
    }
}

#[debug_handler(state = AppState)]
pub async fn new(
    ctx: Ctx,
    cookies: Cookies,
    target: Target,
    Query(params): Query<NewParams>,
) -> Result<Response, WebError> {
    let with_quote = params
        .with_quote
        .unwrap_or(ctx.settings.quote_by_default == Some(QuoteByDefault::Yes));

    spam::NEW_ANSWER.start_at(&cookies, &ctx.config, &target.form_url(&ctx));
    let form_data = MessageInput::for_answer(&ctx, &cookies, target.parent(), with_quote);

    Ok(answer_form(ctx.clone(), &ctx.settings, &target, form_data, FieldErrors::new(), Vec::new(), None)
        .into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    session: Session,
    cookies: Cookies,
    ClientIp(ip): ClientIp,
    target: Target,
    HtmlForm(data): HtmlForm<MessageInput>,
) -> Result<Response, WebError> {
    let parent_url = paths::message_url(&ctx, Some(&target.forum), &target.thread, target.mid);

    if !data.website.is_empty() {
        spam::NEW_ANSWER.log_rejection("honeypot", ip);
        return Ok(Redirect::to(&parent_url).into_response());
    }

    match spam::NEW_ANSWER.check(&cookies, &ctx.config) {
        FormCheck::Valid => {}

        FormCheck::Expired => {
            spam::NEW_ANSWER.start_at(&cookies, &ctx.config, &target.form_url(&ctx));

            let mut errors = FieldErrors::new();
            errors.add("form", spam::EXPIRED_MESSAGE);

            return Ok((
                StatusCode::UNPROCESSABLE_ENTITY,
                answer_form(ctx.clone(), &ctx.settings, &target, data, errors, Vec::new(), None),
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
    let uuid = identity::anonymous_uuid(&ctx);
    let input = data.to_new_message(&ctx, uuid.clone());

    let tags = tags::resolve(&input.tags, &state.pool).await?;
    let errors = create::validate(&input, &tags, &settings, create_tags, &state.pool).await?;

    if !errors.is_empty() {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            answer_form(ctx, &settings, &target, data, errors, tags.unknown.clone(), None),
        )
            .into_response());
    }

    let mentions = accounts::resolve_mentions(&input.content, &state.pool).await?;

    if data.preview {
        let preview = preview_html(&ctx, &input.content, &mentions);
        return Ok(answer_form(ctx, &settings, &target, data, errors, Vec::new(), Some(preview)).into_response());
    }

    if let Err(retry_after) = hit_post_limit(&state, &ctx, ip).await {
        tracing::info!(%ip, "answer creation limit exceeded");
        return Ok(WebError::TooManyRequests(retry_after).response(ctx));
    }

    let opts = CreateOptions {
        create_tags,
        autosubscribe: settings.autosubscribe_on_post.unwrap_or_default(),
    };

    let mut tx = state.pool.begin().await?;

    let message_id =
        create::create_answer(&target.thread, target.parent(), &input, &tags, &mentions, opts, &mut tx).await?;
    cf_jobs::enqueue(NotifyNewMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    state.page_cache.invalidate_all().await;

    if data.save_identity
        && let Some(uuid) = &uuid
    {
        identity::save(&cookies, &ctx.config, uuid, &data);
    }

    session.insert("flash", "Beitrag erfolgreich gespeichert.").await?;

    Ok(helpers::redirect_to_message(&ctx, &target.thread, message_id, StatusCode::SEE_OTHER))
}

fn answer_form(
    ctx: Ctx,
    settings: &Options,
    target: &Target,
    form_data: MessageInput,
    errors: FieldErrors,
    unknown_tags: Vec<String>,
    preview: Option<String>,
) -> NewAnswerTpl {
    let max_tags = settings.max_tags_per_message.unwrap_or(DEFAULT_MAX_TAGS).max(0) as usize;
    let cancel_url = paths::message_url(&ctx, Some(&target.forum), &target.thread, target.mid);

    let parent = if preview.is_none() {
        let root = target.thread.root().unwrap_or(target.parent());
        let builder = PostingBuilder::new(&ctx, &target.thread, root, target.mid, &cancel_url).without_controls();
        Some(builder.posting(target.parent(), None, 2, false).to_string())
    } else {
        None
    };

    NewAnswerTpl {
        title: "Antwort verfassen",
        tag_inputs: form_data.tag_inputs(max_tags),
        show_author: ctx.current_user.is_none(),
        anonymous: ctx.current_user.is_none(),
        max_length: settings.max_message_length.unwrap_or_default(),
        action_url: target.form_url(&ctx),
        cancel_url,
        parent,
        form_data,
        errors,
        unknown_tags,
        preview,
        ctx,
    }
}
