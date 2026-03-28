use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum_extra::extract::Form as HtmlForm;
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::accounts::{self, Author, ContextCount};
use cf_domains::effects::Effects;
use cf_domains::live::LiveEvent;
use cf_domains::messages::composition;
use cf_domains::priv_messages::{self, Column, Conversation, NewPrivMessage, PrivMessage};
use cf_domains::settings::{self, Notify, SortOrder};
use cf_domains::{AppState, media, paths as domain_paths, threads};
use cf_jobs::EnqueueOpts;
use serde::Deserialize;
use sqlx::PgConnection;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, PageLink, hit_post_limit};
use crate::jobs::mails::PrivMessageMailerJob;
use crate::message_input::normalize_content;
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::Ctx;
use crate::paths;
use crate::spam::{self, FormCheck};
use crate::view_options::ViewOptions;
use crate::views::mails::{self as views, MailView};
use crate::views::subnav::Subnav;
use crate::views::users::SortHeader;

const DEFAULT_GREETING_NAME: &str = "du";

#[derive(Debug, Default, Deserialize)]
pub struct ListParams {
    #[serde(default)]
    sort: Column,
    #[serde(default)]
    dir: String,
    #[serde(default)]
    author: String,
}

impl ListParams {
    fn descending(&self) -> bool {
        self.dir != "asc"
    }

    fn dir(&self) -> &'static str {
        if self.descending() { "desc" } else { "asc" }
    }

    fn partner(&self) -> Option<&str> {
        let author = self.author.trim();
        if author.is_empty() { None } else { Some(author) }
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "mails/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    conversations: Vec<Conversation>,
    authors: HashMap<i64, Arc<Author>>,
    headers: Vec<SortHeader>,
    page_links: Vec<PageLink>,
    page: i64,
    sort: &'static str,
    dir: &'static str,
    partner: Option<String>,
    subnav: Subnav,
}

impl IndexTpl {
    fn avatar(&self, conversation: &Conversation) -> Option<String> {
        let author = conversation.partner_id.and_then(|id| self.authors.get(&id));
        paths::avatar_url(&self.ctx.config, author.map(Arc::as_ref))
    }
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    CurrentUser(user): CurrentUser,
    Query(params): Query<ListParams>,
) -> Result<impl IntoResponse, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let per_page = ctx.settings.pagination.unwrap_or(threads::DEFAULT_THREADS_LIMIT).max(1);
    let descending = params.descending();
    let partner = params.partner();

    let mut conn = state.pool.acquire().await?;

    let listed =
        priv_messages::list_conversations(user.user_id, partner, params.sort, descending, page, per_page, &mut conn)
            .await?
            .ok_or(WebError::NotFound)?;

    let partner_ids = listed
        .conversations
        .iter()
        .filter_map(|conversation| conversation.partner_id)
        .collect::<Vec<_>>();
    let authors = accounts::load_authors(&partner_ids, &mut *conn).await?;

    let page_links = helpers::pagination(
        page,
        listed.pages,
        &domain_paths::mails_url(&ctx.config),
        &ctx.url_flags,
        &[
            ("author", partner),
            ("sort", Some(params.sort.as_str())),
            ("dir", Some(params.dir())),
        ],
    );

    Ok(IndexTpl {
        title: "Post",
        conversations: listed.conversations,
        authors,
        headers: views::sort_headers(&ctx, partner, params.sort, descending),
        page_links,
        page,
        sort: params.sort.as_str(),
        dir: params.dir(),
        partner: partner.map(str::to_owned),
        subnav: views::subnav(&ctx),
        ctx,
    })
}

#[derive(Template, WebTemplate)]
#[template(path = "mails/show.html.j2")]
struct ShowTpl {
    ctx: Ctx,
    title: String,
    thread_id: i64,
    partner: String,
    mails: Vec<MailView>,
    subnav: Subnav,
}

#[debug_handler]
pub async fn show(
    State(state): State<AppState>,
    ctx: Ctx,
    CurrentUser(user): CurrentUser,
    Path(thread_id): Path<i64>,
) -> Result<impl IntoResponse, WebError> {
    let ascending = ctx.settings.mail_thread_sort != Some(SortOrder::Descending);
    let mails = priv_messages::get_thread(user.user_id, thread_id, ascending, &state.pool).await?;
    let partner = mails.first().ok_or(WebError::NotFound)?.partner_name().to_owned();

    let marked = priv_messages::mark_thread_read(user.user_id, thread_id, &state.pool).await?;
    let ctx = if marked > 0 {
        Effects::new().counts_changed(user.user_id).apply(&state).await;

        ctx.with_counts(ContextCount {
            mails: (ctx.counts.mails - marked as i64).max(0),
            ..ctx.counts.clone()
        })
    } else {
        ctx
    };

    Ok(ShowTpl {
        title: format!("Post-Verlauf mit {partner}"),
        thread_id,
        partner,
        mails: mails.into_iter().map(|mail| MailView::new(&ctx, mail)).collect(),
        subnav: views::subnav(&ctx),
        ctx,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct NewParams {
    #[serde(
        default,
        deserialize_with = "cf_core::serde_tools::option_string_number::deserialize"
    )]
    parent_id: Option<i64>,
    #[serde(default)]
    quote: String,
    #[serde(
        default,
        deserialize_with = "cf_core::serde_tools::option_string_number::deserialize"
    )]
    message_id: Option<i64>,
    #[serde(
        default,
        deserialize_with = "cf_core::serde_tools::option_string_number::deserialize"
    )]
    recipient_id: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct MailInput {
    #[serde(deserialize_with = "detrim::string")]
    recipient: String,
    #[serde(deserialize_with = "detrim::string")]
    subject: String,
    body: String,
    #[serde(deserialize_with = "cf_core::serde_tools::option_string_number::deserialize")]
    parent_id: Option<i64>,
    #[serde(with = "cf_core::serde_tools::yes_no")]
    preview: bool,
    website: String,
    #[serde(skip)]
    recipient_avatar: Option<String>,
}

#[derive(Template, WebTemplate)]
#[template(path = "mails/new.html.j2")]
struct NewTpl {
    ctx: Ctx,
    title: &'static str,
    form_data: MailInput,
    errors: FieldErrors,
    parent: Option<MailView>,
    preview: Option<String>,
    max_length: i64,
    upload_max: i64,
    cancel_url: String,
    subnav: Subnav,
}

impl NewTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("mail_{name}")
    }
}

#[debug_handler]
pub async fn new(
    State(state): State<AppState>,
    ctx: Ctx,
    cookies: Cookies,
    CurrentUser(user): CurrentUser,
    Query(params): Query<NewParams>,
) -> Result<Response, WebError> {
    let settings = &ctx.settings;
    let mut parent = None;

    let form_data = if let Some(parent_id) = params.parent_id {
        let mail = answerable_mail(user.user_id, parent_id, &state).await?;
        let quoted = if params.quote == "no" {
            String::new()
        } else {
            composition::quote(settings, &mail.body)
        };

        let form_data = MailInput {
            recipient: mail.sender_name.clone(),
            subject: priv_messages::answer_subject(&mail.subject),
            body: composition::compose(settings, Some(&mail.sender_name), &quoted),
            parent_id: Some(mail.priv_message_id),
            preview: false,
            website: String::new(),
            recipient_avatar: None,
        };

        parent = Some(mail);
        form_data
    } else if let Some(message_id) = params.message_id {
        let forum_ids = ctx
            .visible_forums
            .iter()
            .map(|forum| forum.forum_id)
            .collect::<Vec<_>>();
        let message = priv_messages::regarding(message_id, &forum_ids, &state.pool)
            .await?
            .ok_or(WebError::NotFound)?;
        let author_id = message.user_id.ok_or(WebError::NotFound)?;
        let author = accounts::get_active_user(author_id, &state.pool)
            .await?
            .ok_or(WebError::NotFound)?;

        MailInput {
            recipient_avatar: paths::avatar_url(&ctx.config, Some(&author)),
            recipient: author.username,
            subject: format!(
                "Dein Beitrag „{}“ vom {}",
                message.subject,
                helpers::format_date(&message.created_at, settings.date_format_post.as_deref())
            ),
            body: composition::compose(settings, Some(&message.author), ""),
            parent_id: None,
            preview: false,
            website: String::new(),
        }
    } else if let Some(recipient_id) = params.recipient_id {
        let recipient = accounts::get_active_user(recipient_id, &state.pool)
            .await?
            .ok_or(WebError::NotFound)?;

        MailInput {
            body: composition::compose(settings, Some(&recipient.username), ""),
            recipient_avatar: paths::avatar_url(&ctx.config, Some(&recipient)),
            recipient: recipient.username,
            subject: String::new(),
            parent_id: None,
            preview: false,
            website: String::new(),
        }
    } else {
        MailInput {
            body: composition::compose(settings, Some(DEFAULT_GREETING_NAME), ""),
            recipient: String::new(),
            subject: String::new(),
            parent_id: None,
            preview: false,
            website: String::new(),
            recipient_avatar: None,
        }
    };

    spam::NEW_MAIL.start(&cookies, &ctx.config);

    let parent = parent.map(|mail| MailView::new(&ctx, mail));

    Ok(mail_form(ctx, form_data, FieldErrors::new(), parent, None).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    session: Session,
    cookies: Cookies,
    ClientIp(ip): ClientIp,
    CurrentUser(user): CurrentUser,
    HtmlForm(mut data): HtmlForm<MailInput>,
) -> Result<Response, WebError> {
    let mails_url = paths::mails_url(&ctx);

    if !data.website.is_empty() {
        spam::NEW_MAIL.log_rejection("honeypot", ip);
        return Ok(Redirect::to(&mails_url).into_response());
    }

    let parent = match data.parent_id {
        Some(parent_id) => Some(
            priv_messages::get(user.user_id, parent_id, &state.pool)
                .await?
                .ok_or(WebError::NotFound)?,
        ),
        None => None,
    };

    match spam::NEW_MAIL.check(&cookies, &ctx.config) {
        FormCheck::Valid => {}

        FormCheck::Expired => {
            spam::NEW_MAIL.start(&cookies, &ctx.config);

            let mut errors = FieldErrors::new();
            errors.add("form", spam::EXPIRED_MESSAGE);

            let parent = parent.map(|mail| MailView::new(&ctx, mail));
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, mail_form(ctx, data, errors, parent, None)).into_response());
        }

        FormCheck::Rejected(reason) => {
            spam::NEW_MAIL.log_rejection(reason, ip);
            return Ok(Redirect::to(&mails_url).into_response());
        }
    }

    let max_length = ctx.settings.max_message_length.unwrap_or_default().max(0) as usize;
    let body = normalize_content(&data.body);
    let recipient = match &parent {
        Some(parent) => answer_recipient(parent, &state).await?,
        None => named_recipient(&data.recipient, &state).await?,
    };

    let recipient_id = recipient.as_ref().ok().map(|recipient| recipient.user_id);
    let mut errors = priv_messages::validate(&data.subject, &body, user.user_id, recipient_id, max_length);

    let recipient = match recipient {
        Ok(recipient) => {
            data.recipient_avatar = paths::avatar_url(&ctx.config, Some(&recipient));
            Some(recipient)
        }

        Err(message) => {
            errors.add("recipient", message);
            None
        }
    };

    let Some(recipient) = recipient.filter(|_| errors.is_empty()) else {
        let parent = parent.map(|mail| MailView::new(&ctx, mail));
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, mail_form(ctx, data, errors, parent, None)).into_response());
    };

    if data.preview {
        let preview = views::body_html(&ctx, &body, "preview");
        let parent = parent.map(|mail| MailView::new(&ctx, mail));
        return Ok(mail_form(ctx, data, errors, parent, Some(preview)).into_response());
    }

    if let Err(retry_after) = hit_post_limit(&state, &ctx, ip).await {
        tracing::info!(%ip, "mail creation limit exceeded");
        return Err(WebError::TooManyRequests(retry_after));
    }

    let mail = NewPrivMessage {
        sender_id: user.user_id,
        sender_name: user.username.clone(),
        recipient_id: recipient.user_id,
        recipient_name: recipient.username,
        subject: data.subject.clone(),
        body,
        thread_id: parent.as_ref().map(|parent| parent.thread_id),
    };

    let mut tx = state.pool.begin().await?;

    let created = match priv_messages::create(&mail, max_length, &mut tx).await {
        Ok(created) => created,

        Err(CoreError::Validation(errors)) => {
            let parent = parent.map(|mail| MailView::new(&ctx, mail));
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, mail_form(ctx, data, errors, parent, None)).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    if wants_mail(&state, recipient.user_id, &mut tx).await? {
        let job = PrivMessageMailerJob {
            priv_message_id: created.foreign_id,
        };
        cf_jobs::enqueue(job, EnqueueOpts::default(), &mut tx).await?;
    }

    tx.commit().await?;

    Effects::new()
        .notify(LiveEvent::PrivMessageCreated {
            user_id: recipient.user_id,
            sender: user.username.clone(),
            subject: data.subject.clone(),
            path: domain_paths::mail_url(&state.config, created.thread_id, created.foreign_id),
        })
        .apply(&state)
        .await;

    session
        .insert("flash", "Private Nachricht erfolgreich gespeichert.")
        .await?;

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &paths::mail_url(&ctx, created.thread_id, created.own_id)))
}

fn mail_form(
    ctx: Ctx,
    form_data: MailInput,
    errors: FieldErrors,
    parent: Option<MailView>,
    preview: Option<String>,
) -> NewTpl {
    let cancel_url = match &parent {
        Some(parent) => paths::mail_url(&ctx, parent.mail.thread_id, parent.mail.priv_message_id),
        None => paths::mails_url(&ctx),
    };

    NewTpl {
        title: "neue private Nachricht",
        max_length: ctx.settings.max_message_length.unwrap_or_default(),
        upload_max: media::max_filesize_mb(&ctx.settings) * 1024 * 1024,
        subnav: views::subnav(&ctx),
        cancel_url,
        form_data,
        errors,
        parent,
        preview,
        ctx,
    }
}

async fn answerable_mail(owner_id: i64, priv_message_id: i64, state: &AppState) -> Result<PrivMessage, WebError> {
    priv_messages::get(owner_id, priv_message_id, &state.pool)
        .await?
        .filter(PrivMessage::answerable)
        .ok_or(WebError::NotFound)
}

async fn answer_recipient(
    parent: &PrivMessage,
    state: &AppState,
) -> Result<Result<accounts::User, &'static str>, CoreError> {
    let Some(sender_id) = parent.sender_id.filter(|_| parent.received()) else {
        return Ok(Err("gibt es nicht mehr"));
    };

    let recipient = accounts::get_active_user(sender_id, &state.pool).await?;

    Ok(recipient.ok_or("gibt es nicht mehr"))
}

async fn named_recipient(username: &str, state: &AppState) -> Result<Result<accounts::User, &'static str>, CoreError> {
    if username.is_empty() {
        return Ok(Err("darf nicht leer sein"));
    }

    let recipient = accounts::get_active_user_by_username(username, &state.pool).await?;

    Ok(recipient.ok_or("gibt es nicht"))
}

async fn wants_mail(state: &AppState, user_id: i64, conn: &mut PgConnection) -> Result<bool, CoreError> {
    let defaults = state.settings(None);

    let notify = match settings::load_user_settings(user_id, &mut *conn).await? {
        Some(own) => own.options.0.notify_on_new_mail.or(defaults.notify_on_new_mail),
        None => defaults.notify_on_new_mail,
    };

    Ok(notify == Some(Notify::Email))
}

#[derive(Debug, Default, Deserialize)]
pub struct ActionState {
    #[serde(default)]
    p: Option<i64>,
    #[serde(default)]
    origin: String,
    #[serde(default)]
    confirmed: Option<String>,
    #[serde(flatten)]
    list: ListParams,
}

impl ActionState {
    fn confirmed(&self) -> bool {
        self.confirmed.as_deref() == Some("1")
    }

    fn came_from_thread(&self) -> bool {
        self.origin == "thread"
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "mails/confirm_delete.html.j2")]
struct ConfirmDeleteTpl {
    ctx: Ctx,
    title: String,
    hint: &'static str,
    action_url: String,
    cancel_url: String,
    state: ActionState,
    page: i64,
}

#[debug_handler]
pub async fn unread(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    CurrentUser(user): CurrentUser,
    Path((thread_id, priv_message_id)): Path<(i64, i64)>,
    HtmlForm(data): HtmlForm<ActionState>,
) -> Result<Response, WebError> {
    if priv_messages::mark_unread(user.user_id, thread_id, priv_message_id, &state.pool).await? == 0 {
        return Err(WebError::NotFound);
    }

    Effects::new().counts_changed(user.user_id).apply(&state).await;

    session
        .insert("flash", "Private Nachricht erfolgreich als ungelesen markiert.")
        .await?;

    Ok(Redirect::to(&list_url(&ctx, &data)).into_response())
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    CurrentUser(user): CurrentUser,
    Path((thread_id, priv_message_id)): Path<(i64, i64)>,
    HtmlForm(data): HtmlForm<ActionState>,
) -> Result<Response, WebError> {
    if !data.confirmed() {
        let mail = priv_messages::get(user.user_id, priv_message_id, &state.pool)
            .await?
            .filter(|mail| mail.thread_id == thread_id)
            .ok_or(WebError::NotFound)?;

        let cancel_url = if data.came_from_thread() {
            paths::mail_url(&ctx, thread_id, priv_message_id)
        } else {
            list_url(&ctx, &data)
        };

        return Ok(ConfirmDeleteTpl {
            title: format!("Private Nachricht „{}“ löschen?", mail.subject),
            hint: "Die Nachricht wird nur bei Ihnen gelöscht. Das lässt sich nicht rückgängig machen.",
            action_url: paths::mail_action_url(&ctx, thread_id, priv_message_id, "delete"),
            page: data.p.unwrap_or(1),
            cancel_url,
            state: data,
            ctx,
        }
        .into_response());
    }

    if priv_messages::delete(user.user_id, thread_id, priv_message_id, &state.pool).await? == 0 {
        return Err(WebError::NotFound);
    }

    Effects::new().counts_changed(user.user_id).apply(&state).await;

    session
        .insert("flash", "Private Nachricht erfolgreich gelöscht.")
        .await?;

    if data.came_from_thread() {
        let ascending = ctx.settings.mail_thread_sort != Some(SortOrder::Descending);
        let remaining = priv_messages::get_thread(user.user_id, thread_id, ascending, &state.pool).await?;

        if !remaining.is_empty() {
            return Ok(Redirect::to(&paths::mail_thread_url(&ctx, thread_id)).into_response());
        }
    }

    Ok(Redirect::to(&list_url(&ctx, &data)).into_response())
}

#[debug_handler]
pub async fn delete_thread(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    CurrentUser(user): CurrentUser,
    Path(thread_id): Path<i64>,
    HtmlForm(data): HtmlForm<ActionState>,
) -> Result<Response, WebError> {
    if !data.confirmed() {
        let mails = priv_messages::get_thread(user.user_id, thread_id, true, &state.pool).await?;
        let partner = mails.first().ok_or(WebError::NotFound)?.partner_name().to_owned();

        let cancel_url = if data.came_from_thread() {
            paths::mail_thread_url(&ctx, thread_id)
        } else {
            list_url(&ctx, &data)
        };

        return Ok(ConfirmDeleteTpl {
            title: format!("Unterhaltung mit {partner} löschen?"),
            hint: "Die Unterhaltung wird nur bei Ihnen gelöscht, Ihr Gegenüber behält seine Nachrichten. Das lässt \
                   sich nicht rückgängig machen.",
            action_url: paths::mail_thread_action_url(&ctx, thread_id, "delete"),
            page: data.p.unwrap_or(1),
            cancel_url,
            state: data,
            ctx,
        }
        .into_response());
    }

    if priv_messages::delete_thread(user.user_id, thread_id, &state.pool).await? == 0 {
        return Err(WebError::NotFound);
    }

    Effects::new().counts_changed(user.user_id).apply(&state).await;

    session.insert("flash", "Unterhaltung erfolgreich gelöscht.").await?;

    Ok(Redirect::to(&list_url(&ctx, &data)).into_response())
}

fn list_url(ctx: &Ctx, data: &ActionState) -> String {
    helpers::page_url(
        &domain_paths::mails_url(&ctx.config),
        &ctx.url_flags,
        &[
            ("author", data.list.partner()),
            ("sort", Some(data.list.sort.as_str())),
            ("dir", Some(data.list.dir())),
        ],
        data.p.unwrap_or(1),
    )
}
