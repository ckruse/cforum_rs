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
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::articles::{self, ArticleOptions, NewArticle};
use cf_domains::forums::Forum;
use cf_domains::messages::create::CreateOptions;
use cf_domains::messages::update::{Editor, UpdateOptions};
use cf_domains::messages::{Message, MessageRef};
use cf_domains::policies::{CreateArticle, CreateTag, EditArticle, ModerateForum, Policy};
use cf_domains::threads::Thread;
use cf_domains::{AppState, accounts, paths as domain_paths, tags};
use cf_web_base::identity;
use cf_web_base::message_input::MessageInput;
use cf_web_base::middlewares::client_ip::ClientIp;
use cf_web_base::spam::{self, FormCheck};
use cf_web_base::views::posting_form::{Authorship, PostingFormFields};
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::article_input::{ArticleFields, ArticleForm};
use crate::articles::ArticleParams;
use crate::error::WebError;
use crate::helpers::hit_post_limit;
use crate::middlewares::context::Ctx;
use crate::thread_queries::base_query;
use crate::views::message::preview_article_html;
use crate::views::subnav::NavLink;
use crate::{blog, paths};

struct ArticlePreview {
    subject: String,
    thumbnail: Option<String>,
    thumbnail_alt: String,
    excerpt: Option<String>,
    content: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "blog/form.html.j2")]
struct FormTpl {
    ctx: Ctx,
    forum: Arc<Forum>,
    view_all: Option<NavLink>,
    title: &'static str,
    action_url: String,
    cancel_url: String,
    posting: PostingFormFields,
    article: ArticleFields,
    thumbnail: Option<String>,
    thumbnail_dropped: bool,
    article_preview: Option<ArticlePreview>,
}

impl FormTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.posting.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }
}

struct Page<'a> {
    ctx: &'a Ctx,
    forum: &'a Arc<Forum>,
    edit: Option<(&'a Thread, &'a Message)>,
}

impl Page<'_> {
    fn thumbnail(&self) -> Option<String> {
        let (_, root) = self.edit?;
        domain_paths::thumbnail_url(&self.ctx.config, root)
    }

    fn render(
        &self,
        message: MessageInput,
        article: ArticleFields,
        errors: FieldErrors,
        unknown_tags: Vec<String>,
        article_preview: Option<ArticlePreview>,
        thumbnail_dropped: bool,
    ) -> FormTpl {
        let ctx = self.ctx;
        let forum = self.forum;

        let (title, action_url, cancel_url, authorship) = match self.edit {
            Some((thread, _)) => (
                "Artikel bearbeiten",
                paths::blog_edit_article_url(ctx, forum, thread),
                paths::blog_article_url(ctx, forum, thread),
                Authorship::Existing {
                    editable: ModerateForum::new(ctx.actor(), forum).allowed(),
                },
            ),
            None => (
                "neuen Artikel verfassen",
                paths::blog_new_article_url(ctx, forum),
                paths::blog_url(ctx, forum),
                Authorship::New(ctx),
            ),
        };

        FormTpl {
            posting: PostingFormFields::new(&ctx.settings, authorship, message, errors, unknown_tags, None),
            thumbnail: self.thumbnail(),
            ctx: ctx.clone(),
            forum: forum.clone(),
            view_all: None,
            title,
            action_url,
            cancel_url,
            article,
            thumbnail_dropped,
            article_preview,
        }
    }

    fn preview(&self, input: &NewArticle) -> ArticlePreview {
        let excerpt = if input.excerpt.is_empty() {
            None
        } else {
            Some(preview_article_html(self.ctx, &input.excerpt, "preview-e", &input.mentions))
        };

        let thumbnail = if input.remove_thumbnail { None } else { self.thumbnail() };

        ArticlePreview {
            subject: input.message.subject.clone(),
            thumbnail,
            thumbnail_alt: input.thumbnail_alt.clone(),
            excerpt,
            content: preview_article_html(self.ctx, &input.message.content, "preview", &input.mentions),
        }
    }
}

#[debug_handler]
pub async fn new(ctx: Ctx, cookies: Cookies) -> Result<Response, WebError> {
    let forum = blog::blog_forum(&ctx)?;
    CreateArticle::new(ctx.actor(), &forum).check()?;

    spam::NEW_THREAD.start_at(&cookies, &ctx.config, &paths::blog_new_article_url(&ctx, &forum));

    let page = Page {
        ctx: &ctx,
        forum: &forum,
        edit: None,
    };
    let message = MessageInput::from_env(&ctx, &cookies);

    Ok(page
        .render(message, ArticleFields::default(), FieldErrors::new(), Vec::new(), None, false)
        .into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    session: Session,
    cookies: Cookies,
    ClientIp(ip): ClientIp,
    form: ArticleForm,
) -> Result<Response, WebError> {
    let forum = blog::blog_forum(&ctx)?;
    CreateArticle::new(ctx.actor(), &forum).check()?;

    let ArticleForm {
        message: data,
        article,
        thumbnail,
    } = form;

    if !data.website.is_empty() {
        spam::NEW_THREAD.log_rejection("honeypot", ip);
        return Ok(Redirect::to(&paths::blog_url(&ctx, &forum)).into_response());
    }

    let page = Page {
        ctx: &ctx,
        forum: &forum,
        edit: None,
    };
    let dropped = thumbnail.is_some();

    match spam::NEW_THREAD.check(&cookies, &ctx.config) {
        FormCheck::Valid => {}

        FormCheck::Expired => {
            spam::NEW_THREAD.start_at(&cookies, &ctx.config, &paths::blog_new_article_url(&ctx, &forum));

            let mut errors = FieldErrors::new();
            errors.add("form", spam::EXPIRED_MESSAGE);

            let form = page.render(data, article, errors, Vec::new(), None, dropped);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        FormCheck::Rejected(reason) => {
            spam::NEW_THREAD.log_rejection(reason, ip);
            return Ok(Redirect::to(&paths::blog_url(&ctx, &forum)).into_response());
        }
    }

    let settings = &ctx.settings;
    let create_tags = CreateTag::new(ctx.actor()).allowed();
    let uuid = identity::anonymous_uuid(&ctx);
    let mut input = article.to_new_article(data.to_new_message(&ctx, uuid.clone()), thumbnail);

    let tags = tags::resolve(&input.message.tags, &state.pool).await?;
    let errors =
        articles::validate(&input, None, &tags, settings, create_tags, &mut *state.pool.acquire().await?).await?;

    if !errors.is_empty() {
        let form = page.render(data, article, errors, tags.unknown.clone(), None, dropped);
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
    }

    input.mentions = accounts::resolve_mentions(&mentionable(&input), &state.pool).await?;

    if data.preview {
        let preview = page.preview(&input);
        return Ok(page
            .render(data, article, errors, Vec::new(), Some(preview), dropped)
            .into_response());
    }

    if let Err(retry_after) = hit_post_limit(&state, &ctx, ip).await {
        tracing::info!(%ip, "article creation limit exceeded");
        return Err(WebError::TooManyRequests(retry_after));
    }

    let opts = ArticleOptions {
        message: CreateOptions {
            create_tags,
            autosubscribe: settings.autosubscribe_on_post.unwrap_or_default(),
            settings,
        },
        thumbnail_dir: &state.config.thumbnail_dir,
    };

    let mut conn = state.pool.acquire().await?;

    let (thread, effects) = match articles::create_article(&forum, &input, &tags, opts, &mut conn).await {
        Ok(created) => created,

        Err(CoreError::Validation(errors)) => {
            let form = page.render(data, article, errors, tags.unknown.clone(), None, dropped);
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

    session.insert("flash", "Artikel erfolgreich erstellt.").await?;

    Ok(Redirect::to(&paths::blog_article_url(&ctx, &forum, &thread)).into_response())
}

fn mentionable(input: &NewArticle) -> String {
    format!("{}\n\n{}", input.message.content, input.excerpt)
}

async fn load_article(state: &AppState, ctx: &Ctx, params: &ArticleParams) -> Result<(Arc<Forum>, Thread), WebError> {
    let forum = blog::blog_forum(ctx)?;

    let thread = base_query(ctx)
        .slug(params.slug())
        .hide_invisible(false)
        .with_tags(true)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let root = thread.root().ok_or(WebError::NotFound)?;
    EditArticle::new(ctx.actor(), &forum, &thread, root).check()?;

    Ok((forum, thread))
}

#[debug_handler]
pub async fn edit(
    State(state): State<AppState>,
    ctx: Ctx,
    Path(params): Path<ArticleParams>,
) -> Result<Response, WebError> {
    let (forum, thread) = load_article(&state, &ctx, &params).await?;
    let root = thread.root().ok_or(WebError::NotFound)?;

    let page = Page {
        ctx: &ctx,
        forum: &forum,
        edit: Some((&thread, root)),
    };
    let message = MessageInput::for_edit(&ctx, root);

    Ok(page
        .render(message, ArticleFields::for_edit(root), FieldErrors::new(), Vec::new(), None, false)
        .into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    ctx: Ctx,
    session: Session,
    ClientIp(ip): ClientIp,
    Path(params): Path<ArticleParams>,
    form: ArticleForm,
) -> Result<Response, WebError> {
    let (forum, thread) = load_article(&state, &ctx, &params).await?;
    let root = thread.root().ok_or(WebError::NotFound)?;
    let article_url = paths::blog_article_url(&ctx, &forum, &thread);

    let ArticleForm {
        message: data,
        article,
        thumbnail,
    } = form;

    if !data.website.is_empty() {
        tracing::info!(form = "edit_article", reason = "honeypot", %ip, "spam rejected");
        return Ok(Redirect::to(&article_url).into_response());
    }

    let page = Page {
        ctx: &ctx,
        forum: &forum,
        edit: Some((&thread, root)),
    };
    let dropped = thumbnail.is_some();

    let settings = &ctx.settings;
    let create_tags = CreateTag::new(ctx.actor()).allowed();
    let change_author = ModerateForum::new(ctx.actor(), &forum).allowed();
    let mut input = article.to_new_article(data.to_edited_message(root, change_author), thumbnail);

    let tags = tags::resolve(&input.message.tags, &state.pool).await?;
    let errors =
        articles::validate(&input, Some(root), &tags, settings, create_tags, &mut *state.pool.acquire().await?).await?;

    if !errors.is_empty() {
        let form = page.render(data, article, errors, tags.unknown.clone(), None, dropped);
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
    }

    input.mentions = accounts::resolve_mentions(&mentionable(&input), &state.pool).await?;

    if data.preview {
        let preview = page.preview(&input);
        return Ok(page
            .render(data, article, errors, Vec::new(), Some(preview), dropped)
            .into_response());
    }

    let editor = Editor {
        user_id: ctx.user_id(),
        name: match ctx.current_user.as_deref() {
            Some(user) => user.username.clone(),
            None => root.author.clone(),
        },
        change_author,
    };

    let opts = ArticleOptions {
        message: UpdateOptions {
            create_tags,
            delete_versions: false,
            settings,
        },
        thumbnail_dir: &state.config.thumbnail_dir,
    };

    let target = MessageRef {
        forum: &forum,
        thread: &thread,
        message: root,
    };

    let mut conn = state.pool.acquire().await?;

    match articles::update_article(target, &input, &tags, &editor, opts, &mut conn).await {
        Ok(effects) => effects.apply(&state).await,

        Err(CoreError::Validation(errors)) => {
            let form = page.render(data, article, errors, tags.unknown.clone(), None, dropped);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    }

    session.insert("flash", "Artikel erfolgreich gespeichert.").await?;

    Ok(Redirect::to(&article_url).into_response())
}
