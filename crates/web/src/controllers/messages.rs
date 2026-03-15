use std::sync::Arc;

use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Json, debug_handler};
use axum_extra::extract::Form as HtmlForm;
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::badges::NewMessageBadgeDistributorJob;
use cf_domains::forums::Forum;
use cf_domains::live::LiveEvent;
use cf_domains::messages::create::{self, CreateOptions};
use cf_domains::messages::update::{self, Editor, UpdateOptions};
use cf_domains::messages::votes::{self, VoteResult, VoteType};
use cf_domains::messages::{deletion, no_answer, versions as message_versions};
use cf_domains::moderation_queue::{self, Reason, ReportInput};
use cf_domains::notifications::{self, MESSAGE_NOTIFICATION_TYPES};
use cf_domains::page_cache::invalidate_thread;
use cf_domains::policies::{CreateTag, ModerateForum, ModerateMessage, Policy};
use cf_domains::search::IndexMessageJob;
use cf_domains::settings::{Options, QuoteByDefault};
use cf_domains::threads::moderation;
use cf_domains::{AppState, accounts, media, messages, tags};
use cf_jobs::EnqueueOpts;
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, DEFAULT_MAX_TAGS, hit_post_limit};
use crate::jobs::messages::{
    IndexMessageImagesJob, ModerationMailerJob, NotifyMentionsJob, NotifyNewMessageJob, mentioned_users,
};
use crate::message_input::{MessageInput, normalize_tags};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::{Ctx, user_settings};
use crate::return_url::{ReturnTo, return_url, with_anchor};
use crate::spam::{self, FormCheck};
use crate::thread_queries::list_forum_ids;
use crate::views::message::versions::{StandView, stand_view};
use crate::views::message::{MODERATION_REASONS, PostingBuilder, flag_reason_label, preview_html, voting_result};
use crate::{identity, paths};

mod utils;

use utils::{
    AcceptTarget, DeleteVersionTarget, DownvoteTarget, EditTarget, FlagTarget, MessageAction, MessageTarget,
    ModerateTarget, RemoveAction, RetagTarget, SplitTarget, Target, UpvoteTarget, VersionsTarget,
};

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
    form_data: MessageInput,
    errors: FieldErrors,
    tag_inputs: Vec<(usize, String)>,
    min_tags: i64,
    unknown_tags: Vec<String>,
    preview: Option<String>,
    show_author: bool,
    min_length: i64,
    max_length: i64,
    upload_max: i64,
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
    let errors = create::validate(&input, &tags, &settings, create_tags, &mut *state.pool.acquire().await?).await?;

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
        return Err(WebError::TooManyRequests(retry_after));
    }

    let opts = CreateOptions {
        create_tags,
        autosubscribe: settings.autosubscribe_on_post.unwrap_or_default(),
        settings: &settings,
    };

    let mut tx = state.pool.begin().await?;

    let message_id =
        match create::create_answer(&target.thread, target.parent(), &input, &tags, &mentions, opts, &mut tx).await {
            Ok(message_id) => message_id,

            Err(CoreError::Validation(errors)) => {
                let form = answer_form(ctx, &settings, &target, data, errors, tags.unknown.clone(), None);
                return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
            }

            Err(err) => return Err(err.into()),
        };

    cf_jobs::enqueue(NotifyNewMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(IndexMessageImagesJob { message_id }, EnqueueOpts::default(), &mut tx).await?;

    if ctx.user_id().is_some() {
        cf_jobs::enqueue(NewMessageBadgeDistributorJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    }

    tx.commit().await?;

    invalidate_thread(&state, &target.forum, &target.thread, &[]).await?;
    state.live.publish(LiveEvent::MessageCreated {
        forum_id: target.forum.forum_id,
        thread_id: target.thread.thread_id,
        message_id,
        new_thread: false,
    });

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
        min_tags: settings.min_tags_per_message.unwrap_or_default(),
        show_author: ctx.current_user.is_none(),
        anonymous: ctx.current_user.is_none(),
        min_length: settings.min_message_length.unwrap_or_default(),
        max_length: settings.max_message_length.unwrap_or_default(),
        upload_max: media::max_filesize_mb(settings) * 1024 * 1024,
        action_url: target.form_url(&ctx),
        thread_id: target.thread.thread_id,
        cancel_url,
        parent,
        form_data,
        errors,
        unknown_tags,
        preview,
        ctx,
    }
}

#[debug_handler(state = AppState)]
pub async fn subscribe(action: MessageAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    messages::subscribe(action.user_id, action.mid, &action.pool).await?;

    action
        .redirect("Die Nachricht wurde erfolgreich abonniert.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn unsubscribe(action: RemoveAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    messages::unsubscribe(action.user_id, action.mid, &action.pool).await?;

    action
        .redirect("Die Nachricht wurde erfolgreich deabonniert.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn interesting(action: MessageAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    messages::mark_interesting(action.user_id, action.mid, &action.pool).await?;

    action
        .redirect("Die Nachricht wurde erfolgreich als interessant markiert.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn boring(action: RemoveAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    messages::unmark_interesting(action.user_id, action.mid, &action.pool).await?;

    action
        .redirect("Die Nachricht ist nicht länger als interessant markiert.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn unread(State(state): State<AppState>, action: MessageAction) -> Result<Response, WebError> {
    if action.thread.archived {
        return Err(WebError::Forbidden);
    }

    messages::mark_message_unread(action.mid, action.user_id, &action.pool).await?;
    state.live.publish(LiveEvent::CountsChanged {
        user_id: action.user_id,
    });

    let message = "Der Beitrag wurde als ungelesen markiert.";

    if helpers::wants_json(&action.headers) {
        return Ok(helpers::json_message(message));
    }

    action.session.insert("flash", message).await?;

    let forum_url = paths::forum_url(&action.ctx, action.ctx.current_forum.as_deref());
    let anchor = format!("t{}", action.thread.thread_id);

    Ok(Redirect::to(&with_anchor(&forum_url, Some(&anchor))).into_response())
}

#[debug_handler(state = AppState)]
pub async fn upvote(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: UpvoteTarget,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    let result = votes::vote(target.message(), user.user_id, VoteType::Up, &target.ctx.settings, &mut conn).await?;

    voting_response(
        &state,
        &session,
        &headers,
        &target,
        user.user_id,
        vote_message(result),
        params.return_to.as_deref(),
    )
    .await
}

#[debug_handler(state = AppState)]
pub async fn downvote(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: DownvoteTarget,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    let result = votes::vote(target.message(), user.user_id, VoteType::Down, &target.ctx.settings, &mut conn).await?;

    voting_response(
        &state,
        &session,
        &headers,
        &target,
        user.user_id,
        vote_message(result),
        params.return_to.as_deref(),
    )
    .await
}

fn vote_message(result: VoteResult) -> &'static str {
    match result {
        VoteResult::Cast => "Die Bewertung wurde gespeichert.",
        VoteResult::Withdrawn => "Die Bewertung wurde zurückgenommen.",
    }
}

#[debug_handler(state = AppState)]
pub async fn accept(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: AcceptTarget,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    votes::accept(&target.thread, target.message(), user.user_id, &target.ctx.settings, &mut conn).await?;
    state
        .live
        .publish(LiveEvent::thread_changed(&target.forum, &target.thread));

    voting_response(
        &state,
        &session,
        &headers,
        &target,
        user.user_id,
        "Die Antwort wurde als Lösung akzeptiert.",
        params.return_to.as_deref(),
    )
    .await
}

#[debug_handler(state = AppState)]
pub async fn unaccept(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: AcceptTarget,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    votes::unaccept(target.message(), user.user_id, &mut conn).await?;
    state
        .live
        .publish(LiveEvent::thread_changed(&target.forum, &target.thread));

    voting_response(
        &state,
        &session,
        &headers,
        &target,
        user.user_id,
        "Die Antwort ist nicht länger als Lösung akzeptiert.",
        params.return_to.as_deref(),
    )
    .await
}

async fn voting_response<C>(
    state: &AppState,
    session: &Session,
    headers: &HeaderMap,
    target: &MessageTarget<C>,
    user_id: i64,
    message: &'static str,
    return_to: Option<&str>,
) -> Result<Response, WebError> {
    invalidate_thread(state, &target.forum, &target.thread, &[]).await?;
    state.users.invalidate(&user_id).await;
    state.live.publish(LiveEvent::CountsChanged { user_id });

    if let Some(author_id) = target.message().user_id {
        state.users.invalidate(&author_id).await;
        state.live.publish(LiveEvent::CountsChanged { user_id: author_id });
    }

    let vote_state = votes::vote_state(target.mid, user_id, &state.pool).await?;

    state.live.publish(LiveEvent::MessageScored {
        forum_id: target.forum.forum_id,
        thread_id: target.thread.thread_id,
        message_id: target.mid,
        upvotes: vote_state.upvotes.into(),
        downvotes: vote_state.downvotes.into(),
    });

    if !helpers::wants_json(headers) {
        session.insert("flash", message).await?;
        return Ok(helpers::redirect(StatusCode::SEE_OTHER, &target.back_url(headers, return_to)));
    }

    let accept_url = target.action_url(if vote_state.accepted { "unaccept" } else { "accept" });

    Ok(([(header::CACHE_CONTROL, "private, no-cache")], Json(voting_result(&vote_state, accept_url, message)))
        .into_response())
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "messages/retag.html.j2")]
pub struct RetagTpl {
    ctx: Ctx,
    title: String,
    action_url: String,
    cancel_url: String,
    tag_inputs: Vec<(usize, String)>,
    min_tags: i64,
    unknown_tags: Vec<String>,
    errors: FieldErrors,
}

impl RetagTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn tag_unknown(&self, value: &str) -> bool {
        self.unknown_tags.contains(&value.trim().to_lowercase())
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
    let max_tags = settings.max_tags_per_message.unwrap_or(DEFAULT_MAX_TAGS).max(0) as usize;
    let tag_inputs = (0..max_tags.max(tags.len()))
        .map(|i| (i + 1, tags.get(i).cloned().unwrap_or_default()))
        .collect();

    RetagTpl {
        title: format!("Tags neu vergeben: „{}“", target.message().subject),
        action_url: target.action_url("retag"),
        cancel_url: target.message_url(),
        ctx: target.ctx.clone(),
        tag_inputs,
        min_tags: settings.min_tags_per_message.unwrap_or_default(),
        unknown_tags,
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
    HtmlForm(data): HtmlForm<RetagForm>,
) -> Result<Response, WebError> {
    let ctx = &target.ctx;
    let settings = user_settings(&state, ctx.current_user.as_deref(), Some(&target.forum));
    let create_tags = CreateTag::new(ctx.actor()).allowed();
    let names = normalize_tags(&data.tags);

    let tags = tags::resolve(&names, &state.pool).await?;
    let mut tx = state.pool.begin().await?;

    match create::retag(target.message(), &names, &tags, create_tags, &settings, ctx.user_id(), &mut tx).await {
        Ok(()) => {}

        Err(CoreError::Validation(errors)) => {
            let form = retag_form(&target, &settings, &data.tags, tags.unknown.clone(), errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    }

    cf_jobs::enqueue(IndexMessageJob { message_id: target.mid }, EnqueueOpts::default(), &mut tx).await?;
    tx.commit().await?;

    invalidate_thread(&state, &target.forum, &target.thread, &target.message().tags).await?;
    state
        .live
        .publish(LiveEvent::thread_changed(&target.forum, &target.thread));
    session.insert("flash", "Die Tags wurden neu vergeben.").await?;

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &target.message_url()))
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "messages/edit.html.j2")]
pub struct EditTpl {
    ctx: Ctx,
    title: &'static str,
    form_data: MessageInput,
    errors: FieldErrors,
    tag_inputs: Vec<(usize, String)>,
    min_tags: i64,
    unknown_tags: Vec<String>,
    preview: Option<String>,
    show_author: bool,
    min_length: i64,
    max_length: i64,
    upload_max: i64,
    anonymous: bool,
    action_url: String,
    cancel_url: String,
    may_delete_versions: bool,
}

impl EditTpl {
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
        &self.form_data.author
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
    let max_tags = settings.max_tags_per_message.unwrap_or(DEFAULT_MAX_TAGS).max(0) as usize;

    EditTpl {
        title: "Beitrag bearbeiten",
        tag_inputs: form_data.tag_inputs(max_tags),
        min_tags: settings.min_tags_per_message.unwrap_or_default(),
        show_author: ModerateForum::new(ctx.actor(), &target.forum).allowed(),
        anonymous: false,
        min_length: settings.min_message_length.unwrap_or_default(),
        max_length: settings.max_message_length.unwrap_or_default(),
        upload_max: media::max_filesize_mb(settings) * 1024 * 1024,
        action_url: target.action_url("edit"),
        cancel_url: target.message_url(),
        may_delete_versions: ctx.actor().admin(),
        ctx: ctx.clone(),
        form_data,
        errors,
        unknown_tags,
        preview,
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
    HtmlForm(data): HtmlForm<MessageInput>,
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

    let message_id = target.mid;
    let previous = mentioned_users(message);
    let mut tx = state.pool.begin().await?;

    match update::update_message(message, &input, &tags, &mentions, &editor, opts, &mut tx).await {
        Ok(()) => {}

        Err(CoreError::Validation(errors)) => {
            let form = edit_form(&target, &settings, data, errors, tags.unknown.clone(), None);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    }

    cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(IndexMessageImagesJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(NotifyMentionsJob { message_id, previous }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    invalidate_thread(&state, &target.forum, &target.thread, &target.message().tags).await?;
    state
        .live
        .publish(LiveEvent::thread_changed(&target.forum, &target.thread));
    session.insert("flash", "Beitrag erfolgreich gespeichert.").await?;

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &target.message_url()))
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "threads/split.html.j2")]
pub struct SplitTpl {
    ctx: Ctx,
    title: &'static str,
    form_data: MessageInput,
    errors: FieldErrors,
    tag_inputs: Vec<(usize, String)>,
    min_tags: i64,
    unknown_tags: Vec<String>,
    preview: Option<String>,
    show_author: bool,
    min_length: i64,
    max_length: i64,
    upload_max: i64,
    anonymous: bool,
    action_url: String,
    cancel_url: String,
    forums: Vec<Arc<Forum>>,
}

impl SplitTpl {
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
        &self.form_data.author
    }

    fn forum_selected(&self, forum_id: &i64) -> bool {
        self.form_data.forum_id == Some(*forum_id)
    }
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
    let max_tags = settings.max_tags_per_message.unwrap_or(DEFAULT_MAX_TAGS).max(0) as usize;

    SplitTpl {
        title: "Thread teilen",
        tag_inputs: form_data.tag_inputs(max_tags),
        min_tags: settings.min_tags_per_message.unwrap_or_default(),
        show_author: true,
        anonymous: false,
        min_length: settings.min_message_length.unwrap_or_default(),
        max_length: settings.max_message_length.unwrap_or_default(),
        upload_max: media::max_filesize_mb(settings) * 1024 * 1024,
        action_url: target.action_url("split"),
        cancel_url: target.message_url(),
        forums: helpers::moderated_forums(ctx),
        ctx: ctx.clone(),
        form_data,
        errors,
        unknown_tags,
        preview,
    }
}

#[debug_handler(state = AppState)]
pub async fn split_confirm(State(state): State<AppState>, target: SplitTarget) -> Result<Response, WebError> {
    let settings = user_settings(&state, target.ctx.current_user.as_deref(), Some(&target.forum));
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
    HtmlForm(data): HtmlForm<MessageInput>,
) -> Result<Response, WebError> {
    if !data.website.is_empty() {
        tracing::info!(form = "split_thread", reason = "honeypot", %ip, "spam rejected");
        return Ok(Redirect::to(&target.message_url()).into_response());
    }

    let ctx = &target.ctx;
    let message = target.message();
    let settings = user_settings(&state, ctx.current_user.as_deref(), Some(&target.forum));
    let create_tags = CreateTag::new(ctx.actor()).allowed();
    let input = data.to_edited_message(message, true);

    let tags = tags::resolve(&input.tags, &state.pool).await?;
    let mut errors =
        update::validate(&input, message, &tags, &settings, create_tags, &mut *state.pool.acquire().await?).await?;

    let to = match helpers::moderated_forums(ctx)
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
    let previous = mentioned_users(message);
    let mut tx = state.pool.begin().await?;

    match update::update_message(message, &input, &tags, &mentions, &editor, opts, &mut tx).await {
        Ok(()) => {}

        Err(CoreError::Validation(errors)) => {
            let form = split_form(&target, &settings, data, errors, tags.unknown.clone(), None);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    }

    let new_thread =
        moderation::split_thread(&target.thread, message, &input.subject, &target.forum, &to, user.user_id, &mut tx)
            .await?;

    cf_jobs::enqueue(IndexMessageImagesJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(NotifyMentionsJob { message_id, previous }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    invalidate_thread(&state, &target.forum, &target.thread, &message.tags).await?;
    state
        .live
        .publish(LiveEvent::thread_changed(&target.forum, &target.thread));
    invalidate_thread(&state, &to, &new_thread, &[]).await?;
    state.live.publish(LiveEvent::thread_changed(&to, &new_thread));
    session.insert("flash", "Der Thread wurde geteilt.").await?;

    let url = paths::message_url(ctx, Some(&to), &new_thread, message_id);

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &url))
}

#[derive(Template, WebTemplate)]
#[template(path = "messages/versions.html.j2")]
pub struct VersionsTpl {
    ctx: Ctx,
    title: String,
    message_url: String,
    stands: Vec<StandView>,
}

#[debug_handler(state = AppState)]
pub async fn versions(State(state): State<AppState>, target: VersionsTarget) -> Result<Response, WebError> {
    let message = target.message();
    let all = message_versions::stands(message, &update::versions(target.mid, &state.pool).await?);

    let compared = tokio::task::spawn_blocking(move || message_versions::compare(all))
        .await
        .map_err(|err| WebError::Internal(err.to_string()))?;

    let ctx = &target.ctx;
    let admin = ctx.actor().admin();

    let stands = compared
        .into_iter()
        .map(|compared| {
            let delete_url = match compared.stand.version_id {
                Some(id) if admin => Some(target.action_url(&format!("versions/{id}/delete"))),
                _ => None,
            };

            stand_view(ctx, compared, delete_url)
        })
        .collect();

    Ok(VersionsTpl {
        title: format!("Versions-Historie des Beitrags „{}“", message.subject),
        message_url: target.message_url(),
        stands,
        ctx: ctx.clone(),
    }
    .into_response())
}

#[derive(Debug, Deserialize)]
pub struct VersionParams {
    version_id: i64,
}

#[debug_handler(state = AppState)]
pub async fn delete_version(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    target: DeleteVersionTarget,
    Path(VersionParams { version_id }): Path<VersionParams>,
) -> Result<Response, WebError> {
    let version = update::get_version(target.mid, version_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let mut conn = state.pool.acquire().await?;
    update::delete_version(&version, user.user_id, &mut conn).await?;

    session.insert("flash", "Die Version wurde gelöscht.").await?;

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &target.action_url("versions")))
}

#[debug_handler]
pub async fn mark_all_read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    ctx: Ctx,
    headers: HeaderMap,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let forum_ids = list_forum_ids(&ctx);

    let marked = messages::mark_all_read(user.user_id, &forum_ids, &state.pool).await?;

    let deleted = if ctx.settings.delete_read_notifications == Some(true) {
        notifications::delete_for_forums(user.user_id, &forum_ids, &MESSAGE_NOTIFICATION_TYPES, &state.pool).await?
    } else {
        0
    };

    if marked > 0 || deleted > 0 {
        state.live.publish(LiveEvent::CountsChanged { user_id: user.user_id });
    }

    let fallback = paths::forum_url(&ctx, ctx.current_forum.as_deref());
    let url = return_url(&ctx.config, &headers, params.return_to.as_deref(), &fallback, None);

    Ok(Redirect::to(&url).into_response())
}

#[derive(Debug, Default, Deserialize)]
pub struct ReasonForm {
    #[serde(default)]
    reason: String,
    #[serde(default, deserialize_with = "detrim::string")]
    custom_reason: String,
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
    input: ReasonForm,
    errors: FieldErrors,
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
        ctx: target.ctx.clone(),
        input,
        errors,
    }
}

fn no_answer_form(target: &ModerateTarget, input: ReasonForm, errors: FieldErrors) -> ModerateTpl {
    ModerateTpl {
        title: format!("Antworten auf „{}“ verbieten", target.message().subject),
        details: "Auf den Beitrag und alle Antworten darauf kann nicht mehr geantwortet werden. Ein öffentlicher \
                  Grund wird am Beitrag angezeigt.",
        submit_label: "Antworten verbieten",
        action_url: target.action_url("no-answer"),
        cancel_url: target.message_url(),
        ctx: target.ctx.clone(),
        input,
        errors,
    }
}

fn public_reason(form: &ReasonForm) -> Result<Option<&str>, FieldErrors> {
    let mut errors = FieldErrors::new();

    match form.reason.as_str() {
        "none" => return Ok(None),
        "custom" if form.custom_reason.is_empty() => errors.add("custom_reason", "Bitte gib einen Grund an."),
        "custom" => return Ok(Some(&form.custom_reason)),
        key if MODERATION_REASONS.iter().any(|(k, _)| *k == key) => return Ok(Some(key)),
        _ => errors.add("reason", "Bitte wähle einen Grund aus."),
    }

    Err(errors)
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
    target: ModerateTarget,
    HtmlForm(form): HtmlForm<ReasonForm>,
) -> Result<Response, WebError> {
    let reason = match public_reason(&form) {
        Ok(reason) => reason,
        Err(errors) => {
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, delete_form(&target, form, errors)).into_response());
        }
    };

    ModerateMessage::new(target.ctx.actor(), &target.forum, reason.is_some()).check()?;

    let mut conn = state.pool.acquire().await?;
    let notified = deletion::delete(target.message(), reason, user.user_id, &mut conn).await?;

    invalidate_thread(&state, &target.forum, &target.thread, &[]).await?;
    state
        .live
        .publish(LiveEvent::thread_changed(&target.forum, &target.thread));

    for user_id in notified {
        state.live.publish(LiveEvent::CountsChanged { user_id });
    }

    session.insert("flash", "Der Beitrag wurde gelöscht.").await?;

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &target.message_url()))
}

#[debug_handler(state = AppState)]
pub async fn no_answer_confirm(target: ModerateTarget) -> Result<Response, WebError> {
    Ok(no_answer_form(&target, ReasonForm::default(), FieldErrors::new()).into_response())
}

#[debug_handler(state = AppState)]
pub async fn no_answer(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    target: ModerateTarget,
    HtmlForm(form): HtmlForm<ReasonForm>,
) -> Result<Response, WebError> {
    let reason = match public_reason(&form) {
        Ok(reason) => reason,
        Err(errors) => {
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, no_answer_form(&target, form, errors)).into_response());
        }
    };

    ModerateMessage::new(target.ctx.actor(), &target.forum, reason.is_some()).check()?;

    let mut conn = state.pool.acquire().await?;
    no_answer::forbid(target.message(), reason, user.user_id, &mut conn).await?;

    invalidate_thread(&state, &target.forum, &target.thread, &[]).await?;
    state
        .live
        .publish(LiveEvent::thread_changed(&target.forum, &target.thread));
    session
        .insert("flash", "Antworten auf den Beitrag wurden verboten.")
        .await?;

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &target.message_url()))
}

#[debug_handler(state = AppState)]
pub async fn answer(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    target: ModerateTarget,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    no_answer::allow(target.message(), user.user_id, &mut conn).await?;

    invalidate_thread(&state, &target.forum, &target.thread, &[]).await?;
    state
        .live
        .publish(LiveEvent::thread_changed(&target.forum, &target.thread));
    session
        .insert("flash", "Antworten auf den Beitrag sind wieder erlaubt.")
        .await?;

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &target.message_url()))
}

#[debug_handler(state = AppState)]
pub async fn restore(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    target: ModerateTarget,
) -> Result<Response, WebError> {
    let mut tx = state.pool.begin().await?;

    for message_id in deletion::restore(target.message(), user.user_id, &mut tx).await? {
        cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
        cf_jobs::enqueue(IndexMessageImagesJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    }

    tx.commit().await?;

    invalidate_thread(&state, &target.forum, &target.thread, &[]).await?;
    state
        .live
        .publish(LiveEvent::thread_changed(&target.forum, &target.thread));
    session.insert("flash", "Der Beitrag wurde wiederhergestellt.").await?;

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &target.message_url()))
}

#[derive(Debug, Default, Deserialize)]
pub struct FlagForm {
    #[serde(default)]
    reason: String,
    #[serde(default, deserialize_with = "detrim::string")]
    duplicate_url: String,
    #[serde(default, deserialize_with = "detrim::string")]
    custom_reason: String,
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
}

impl FlagTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }

    fn reason_label(&self, reason: &Reason) -> &'static str {
        flag_reason_label(*reason)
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
        ctx: target.ctx.clone(),
        input,
        errors,
    }
}

#[debug_handler(state = AppState)]
pub async fn flag_confirm(target: FlagTarget) -> Result<Response, WebError> {
    Ok(flag_form(&target, ReportInput::default(), FieldErrors::new()).into_response())
}

#[debug_handler(state = AppState)]
pub async fn flag(
    State(state): State<AppState>,
    session: Session,
    target: FlagTarget,
    HtmlForm(form): HtmlForm<FlagForm>,
) -> Result<Response, WebError> {
    let input = ReportInput::from(form);
    let mut tx = state.pool.begin().await?;

    let entry = match moderation_queue::report(target.message(), &input, &mut tx).await {
        Ok(entry) => entry,

        Err(CoreError::Validation(errors)) => {
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, flag_form(&target, input, errors)).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    if let Some(entry) = entry {
        cf_jobs::enqueue(
            ModerationMailerJob {
                entry_id: entry.moderation_queue_entry_id,
            },
            EnqueueOpts::default(),
            &mut tx,
        )
        .await?;
    }

    tx.commit().await?;

    session
        .insert("flash", "Der Beitrag wurde erfolgreich gemeldet.")
        .await?;

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &target.message_url()))
}
