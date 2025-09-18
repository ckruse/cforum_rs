use std::time::Duration;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum_extra::extract::Form as HtmlForm;
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::page_cache::{CachePolicy, Site};
use cf_domains::policies::{CreateTag, EditTag, EditTagSynonyms, Policy};
use cf_domains::tags::synonyms::{self, Synonym};
use cf_domains::tags::{RelatedTag, Tag};
use cf_domains::{AppState, paths, tags, threads};
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::page_cache;
use crate::thread_queries::visibility;
use crate::view_options::ViewOptions;
use crate::views::feeds::atom_tag_feed;
use crate::views::subnav::{NavLink, PageNav, Subnav};
use crate::views::threads::ThreadListBuilder;

mod utils;

use utils::TagAction;

const CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const RELATED_TAGS: i64 = 10;
const FEED_ENTRIES: i64 = 50;
const ATOM_CONTENT_TYPE: &str = "application/atom+xml; charset=utf-8";

fn cache_policy() -> CachePolicy {
    CachePolicy {
        ttl: Some(CACHE_TTL),
        max_age: None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Name,
    Count,
}

#[derive(Debug, Default, Deserialize)]
pub struct IndexParams {
    #[serde(default)]
    q: String,
    #[serde(default)]
    sort: Sort,
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "tags/index.html.j2")]
pub struct ListTpl {
    ctx: Ctx,
    tags: Vec<SizedTag>,
    visible: usize,
    q: String,
    sort: Sort,
    subnav: Subnav,
    title: &'static str,
}

#[derive(Debug)]
pub struct SizedTag {
    pub tag: Tag,
    pub step: u8,
    pub visible: bool,
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    Query(params): Query<IndexParams>,
) -> Result<Response, WebError> {
    let tags = tags::list_tags(&state.pool).await?;

    let min = tags.iter().map(|t| t.num_messages).min().unwrap_or(0);
    let max = tags.iter().map(|t| t.num_messages).max().unwrap_or(0);

    let q = params.q.trim().to_owned();
    let needle = q.to_lowercase();

    let mut tags = tags
        .into_iter()
        .map(|tag| SizedTag {
            step: size_step(tag.num_messages, min, max),
            visible: tag.tag_name.to_lowercase().contains(&needle),
            tag,
        })
        .collect::<Vec<_>>();

    if params.sort == Sort::Count {
        tags.sort_by_key(|sized| std::cmp::Reverse(sized.tag.num_messages));
    }

    let mut actions = Vec::new();

    if CreateTag::new(ctx.actor()).allowed() {
        actions.push(NavLink::new("neues Tag", paths::new_tag_path(&ctx.config)));
    }

    let response = ListTpl {
        subnav: Subnav::build(
            &ctx,
            PageNav {
                actions,
                ..PageNav::default()
            },
        ),
        visible: tags.iter().filter(|tag| tag.visible).count(),
        ctx: ctx.clone(),
        tags,
        q,
        sort: params.sort,
        title: "Tags",
    }
    .into_response();

    Ok(page_cache::cacheable(&ctx, response, cache_policy()))
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "tags/show.html.j2")]
pub struct ShowTpl {
    ctx: Ctx,
    title: String,
    tag: Tag,
    synonyms: Vec<Synonym>,
    headers: Vec<String>,
    total: i64,
    page_links: Vec<PageLink>,
    related: Vec<RelatedTag>,
    may_edit: bool,
    may_edit_synonyms: bool,
}

#[debug_handler]
pub async fn show(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Path(slug): Path<String>,
) -> Result<Response, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let mut conn = state.pool.acquire().await?;

    let tag = tags::get_tag_by_slug(&slug, &mut *conn)
        .await?
        .ok_or(WebError::NotFound)?;
    let page = page.unwrap_or(1);
    let per_page = ctx.settings.pagination.unwrap_or(threads::DEFAULT_THREADS_LIMIT).max(1);
    let vis = visibility(&ctx);

    let mut tagged = tags::messages_for_tag(&tag, &vis, page, per_page, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let message_ids = tagged
        .messages
        .iter()
        .map(|tagged| tagged.message.message_id)
        .collect::<Vec<_>>();
    let mut message_tags = tags::list_for_messages(&message_ids, &mut *conn).await?;

    for tagged in &mut tagged.messages {
        tagged.message.tags = message_tags.remove(&tagged.message.message_id).unwrap_or_default();
    }

    let synonyms = synonyms::list_synonyms(tag.tag_id, &mut *conn).await?;
    let related = tags::related_tags(tag.tag_id, &vis, RELATED_TAGS, &mut conn).await?;
    let base_url = paths::show_tag_path(&ctx.config, &tag);
    let current_url = helpers::page_url(&base_url, &ctx.url_flags, &[], page);

    let builder = ThreadListBuilder::new(&ctx, &current_url);
    let headers = tagged
        .messages
        .iter()
        .map(|tagged| {
            builder
                .message_header(&tagged.thread, &tagged.message, false)
                .to_string()
        })
        .collect();

    let response = ShowTpl {
        title: format!("Tag „{}“", tag.tag_name),
        page_links: helpers::pagination(page, tagged.pages, &base_url, &ctx.url_flags, &[]),
        headers,
        total: tagged.total,
        may_edit: EditTag::new(ctx.actor()).allowed(),
        may_edit_synonyms: EditTagSynonyms::new(ctx.actor()).allowed(),
        ctx: ctx.clone(),
        tag,
        synonyms,
        related,
    }
    .into_response();

    Ok(page_cache::cacheable(&ctx, response, cache_policy()))
}

#[debug_handler]
pub async fn feed(State(state): State<AppState>, ctx: Ctx, Path(slug): Path<String>) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;

    let tag = tags::get_tag_by_slug(&slug, &mut *conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let tagged = tags::messages_for_tag(&tag, &visibility(&ctx), 1, FEED_ENTRIES, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let xml = atom_tag_feed(&ctx, &tag, &tagged.messages)?;
    let response = ([(header::CONTENT_TYPE, ATOM_CONTENT_TYPE)], xml).into_response();

    Ok(page_cache::cacheable(&ctx, response, cache_policy()))
}

#[derive(Debug, Deserialize)]
pub struct TagForm {
    #[serde(default, deserialize_with = "detrim::string")]
    tag_name: String,
    #[serde(default)]
    suggest: Vec<bool>,
}

impl TagForm {
    fn suggest(&self) -> bool {
        self.suggest.contains(&true)
    }
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "tags/form.html.j2")]
pub struct FormTpl {
    ctx: Ctx,
    title: String,
    action_url: String,
    cancel_url: String,
    submit: &'static str,
    tag_name: String,
    suggest: bool,
    errors: FieldErrors,
}

impl FormTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("tag_{name}")
    }
}

fn new_form(ctx: Ctx, tag_name: String, suggest: bool, errors: FieldErrors) -> FormTpl {
    FormTpl {
        title: "Neues Tag".to_owned(),
        action_url: paths::tags_path(&ctx.config),
        cancel_url: paths::tags_path(&ctx.config),
        submit: "Tag anlegen",
        ctx,
        tag_name,
        suggest,
        errors,
    }
}

fn edit_form(ctx: Ctx, tag: &Tag, tag_name: String, suggest: bool, errors: FieldErrors) -> FormTpl {
    FormTpl {
        title: format!("Tag „{}“ bearbeiten", tag.tag_name),
        action_url: paths::edit_tag_path(&ctx.config, tag),
        cancel_url: paths::show_tag_path(&ctx.config, tag),
        submit: "Tag speichern",
        ctx,
        tag_name,
        suggest,
        errors,
    }
}

#[debug_handler(state = AppState)]
pub async fn new(_user: CurrentUser, ctx: Ctx) -> Result<Response, WebError> {
    CreateTag::new(ctx.actor()).check()?;

    Ok(new_form(ctx, String::new(), true, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    _user: CurrentUser,
    ctx: Ctx,
    session: Session,
    HtmlForm(data): HtmlForm<TagForm>,
) -> Result<Response, WebError> {
    CreateTag::new(ctx.actor()).check()?;

    let suggest = data.suggest();
    let mut tx = state.pool.begin().await?;
    let errors = tags::name_problems(&data.tag_name, None, &mut tx).await?;

    if !errors.is_empty() {
        return Ok(unprocessable(new_form(ctx, data.tag_name, suggest, errors)));
    }

    let tag = match tags::create_tag(&data.tag_name, suggest, ctx.user_id(), &mut tx).await {
        Ok(tag) => tag,
        Err(CoreError::Validation(errors)) => {
            return Ok(unprocessable(new_form(ctx, data.tag_name, suggest, errors)));
        }
        Err(err) => return Err(err.into()),
    };

    tx.commit().await?;

    state.page_cache.invalidate(Site::Forum, &["/tags"]).await;
    session.insert("flash", "Das Tag wurde erfolgreich angelegt.").await?;

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &paths::show_tag_path(&ctx.config, &tag)))
}

#[debug_handler(state = AppState)]
pub async fn edit(action: TagAction) -> Result<Response, WebError> {
    EditTag::new(action.ctx.actor()).check()?;

    let TagAction { ctx, tag, .. } = action;
    Ok(edit_form(ctx, &tag, tag.tag_name.clone(), tag.suggest, FieldErrors::new()).into_response())
}

#[debug_handler(state = AppState)]
pub async fn update(action: TagAction, HtmlForm(data): HtmlForm<TagForm>) -> Result<Response, WebError> {
    EditTag::new(action.ctx.actor()).check()?;

    let suggest = data.suggest();
    let mut tx = action.state.pool.begin().await?;
    let errors = tags::name_problems(&data.tag_name, Some(action.tag.tag_id), &mut tx).await?;

    if !errors.is_empty() {
        let form = edit_form(action.ctx.clone(), &action.tag, data.tag_name, suggest, errors);
        return Ok(unprocessable(form));
    }

    let tag = match tags::update_tag(action.tag.tag_id, &data.tag_name, suggest, action.ctx.user_id(), &mut tx).await {
        Ok(tag) => tag,
        Err(CoreError::Validation(errors)) => {
            let form = edit_form(action.ctx.clone(), &action.tag, data.tag_name, suggest, errors);
            return Ok(unprocessable(form));
        }
        Err(err) => return Err(err.into()),
    };

    if tag.tag_name != action.tag.tag_name {
        let message_ids = tags::message_ids(tag.tag_id, &mut *tx).await?;
        tags::reindex(&message_ids, &mut tx).await?;
    }

    tx.commit().await?;

    action.state.page_cache.invalidate_all().await;

    action
        .redirect("Das Tag wurde erfolgreich gespeichert.", &paths::show_tag_path(&action.ctx.config, &tag))
        .await
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "tags/merge.html.j2")]
pub struct MergeTpl {
    ctx: Ctx,
    title: String,
    tag: Tag,
    tags: Vec<Tag>,
    selected: Option<i64>,
    errors: FieldErrors,
}

impl MergeTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("merge_{name}")
    }

    fn is_selected(&self, tag: &Tag) -> bool {
        self.selected == Some(tag.tag_id)
    }
}

async fn merge_form(
    ctx: Ctx,
    tag: Tag,
    selected: Option<i64>,
    errors: FieldErrors,
    state: &AppState,
) -> Result<MergeTpl, WebError> {
    let tags = tags::list_tags(&state.pool)
        .await?
        .into_iter()
        .filter(|other| other.tag_id != tag.tag_id)
        .collect();

    Ok(MergeTpl {
        title: format!("Tag „{}“ zusammenführen", tag.tag_name),
        ctx,
        tag,
        tags,
        selected,
        errors,
    })
}

#[debug_handler(state = AppState)]
pub async fn edit_merge(action: TagAction) -> Result<Response, WebError> {
    EditTag::new(action.ctx.actor()).check()?;

    let TagAction { ctx, state, tag, .. } = action;
    Ok(merge_form(ctx, tag, None, FieldErrors::new(), &state)
        .await?
        .into_response())
}

#[derive(Debug, Deserialize)]
pub struct MergeForm {
    #[serde(
        default,
        deserialize_with = "cf_core::serde_tools::option_string_number::deserialize"
    )]
    existing_tag_id: Option<i64>,
}

#[debug_handler(state = AppState)]
pub async fn merge(action: TagAction, HtmlForm(data): HtmlForm<MergeForm>) -> Result<Response, WebError> {
    EditTag::new(action.ctx.actor()).check()?;

    let mut tx = action.state.pool.begin().await?;

    let target = match data.existing_tag_id {
        Some(tag_id) if tag_id != action.tag.tag_id => tags::get_tag_by_id(tag_id, &mut *tx).await?,
        _ => None,
    };

    let Some(target) = target else {
        let mut errors = FieldErrors::new();
        errors.add("existing_tag_id", "Bitte wähle ein anderes Tag aus.");

        let form =
            merge_form(action.ctx.clone(), action.tag.clone(), data.existing_tag_id, errors, &action.state).await?;
        return Ok(unprocessable(form));
    };

    let message_ids = tags::merge(&action.tag, &target, action.ctx.user_id(), &mut tx).await?;
    tags::reindex(&message_ids, &mut tx).await?;
    tx.commit().await?;

    let flash = format!(
        "Das Tag „{}“ wurde erfolgreich mit dem Tag „{}“ zusammengeführt.",
        action.tag.tag_name, target.tag_name
    );

    action.state.page_cache.invalidate_all().await;

    action
        .redirect(&flash, &paths::show_tag_path(&action.ctx.config, &target))
        .await
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "tags/confirm_delete.html.j2")]
pub struct ConfirmDeleteTpl {
    ctx: Ctx,
    title: String,
    question: String,
    details: String,
    action_url: String,
    cancel_url: String,
    submit: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct DeleteForm {
    #[serde(default)]
    confirmed: Option<String>,
}

impl DeleteForm {
    fn confirmed(&self) -> bool {
        self.confirmed.as_deref() == Some("1")
    }
}

#[debug_handler(state = AppState)]
pub async fn delete(action: TagAction, HtmlForm(data): HtmlForm<DeleteForm>) -> Result<Response, WebError> {
    EditTag::new(action.ctx.actor()).check()?;

    let tag = &action.tag;

    if !data.confirmed() {
        let synonym_count = synonyms::list_synonyms(tag.tag_id, &action.state.pool).await?.len();

        return Ok(ConfirmDeleteTpl {
            title: format!("Tag „{}“ löschen", tag.tag_name),
            question: format!("Soll das Tag „{}“ wirklich gelöscht werden?", tag.tag_name),
            details: format!(
                "Das Tag wird von {} Beiträgen entfernt, {synonym_count} Synonyme werden mit gelöscht. Das lässt sich \
                 nicht rückgängig machen.",
                tag.num_messages
            ),
            action_url: paths::delete_tag_path(&action.ctx.config, tag),
            cancel_url: paths::show_tag_path(&action.ctx.config, tag),
            submit: format!("Tag „{}“ löschen", tag.tag_name),
            ctx: action.ctx.clone(),
        }
        .into_response());
    }

    let mut tx = action.state.pool.begin().await?;
    let message_ids = tags::delete_tag(tag, action.ctx.user_id(), &mut tx).await?;
    tags::reindex(&message_ids, &mut tx).await?;
    tx.commit().await?;

    let flash = format!("Das Tag „{}“ wurde gelöscht.", tag.tag_name);
    action.state.page_cache.invalidate_all().await;
    action.redirect(&flash, &paths::tags_path(&action.ctx.config)).await
}

#[derive(Debug, Deserialize)]
pub struct SynonymForm {
    #[serde(default, deserialize_with = "detrim::string")]
    synonym: String,
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "tags/synonym_form.html.j2")]
pub struct SynonymFormTpl {
    ctx: Ctx,
    title: String,
    tag: Tag,
    action_url: String,
    submit: &'static str,
    synonym: String,
    errors: FieldErrors,
}

impl SynonymFormTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("synonym_{name}")
    }

    fn help(&self) -> String {
        format!("wird beim Schreiben als „{}“ erkannt", self.tag.tag_name)
    }
}

fn new_synonym_form(ctx: Ctx, tag: Tag, synonym: String, errors: FieldErrors) -> SynonymFormTpl {
    SynonymFormTpl {
        title: format!("Neues Synonym für „{}“", tag.tag_name),
        action_url: paths::new_synonym_path(&ctx.config, &tag),
        submit: "Synonym anlegen",
        ctx,
        tag,
        synonym,
        errors,
    }
}

fn edit_synonym_form(ctx: Ctx, tag: Tag, existing: &Synonym, synonym: String, errors: FieldErrors) -> SynonymFormTpl {
    SynonymFormTpl {
        title: format!("Synonym „{}“ bearbeiten", existing.synonym),
        action_url: paths::edit_synonym_path(&ctx.config, &tag, existing),
        submit: "Synonym speichern",
        ctx,
        tag,
        synonym,
        errors,
    }
}

async fn load_synonym(action: &TagAction, synonym_id: i64) -> Result<Synonym, WebError> {
    synonyms::get_synonym(action.tag.tag_id, synonym_id, &action.state.pool)
        .await?
        .ok_or(WebError::NotFound)
}

#[debug_handler(state = AppState)]
pub async fn new_synonym(action: TagAction) -> Result<Response, WebError> {
    EditTagSynonyms::new(action.ctx.actor()).check()?;

    let TagAction { ctx, tag, .. } = action;
    Ok(new_synonym_form(ctx, tag, String::new(), FieldErrors::new()).into_response())
}

#[debug_handler(state = AppState)]
pub async fn create_synonym(action: TagAction, HtmlForm(data): HtmlForm<SynonymForm>) -> Result<Response, WebError> {
    EditTagSynonyms::new(action.ctx.actor()).check()?;

    let mut conn = action.state.pool.acquire().await?;
    let mut errors = synonyms::synonym_problems(&data.synonym, None, &mut conn).await?;

    if errors.is_empty() {
        match synonyms::create_synonym(action.tag.tag_id, &data.synonym, action.ctx.user_id(), &mut *conn).await {
            Ok(_) => {}
            Err(CoreError::Validation(conflict)) => errors = conflict,
            Err(err) => return Err(err.into()),
        }
    }

    if !errors.is_empty() {
        return Ok(unprocessable(new_synonym_form(action.ctx.clone(), action.tag.clone(), data.synonym, errors)));
    }

    let flash = format!("Das Synonym „{}“ wurde angelegt.", data.synonym);
    action.invalidate_tag_page().await;
    action
        .redirect(&flash, &paths::show_tag_path(&action.ctx.config, &action.tag))
        .await
}

#[debug_handler(state = AppState)]
pub async fn edit_synonym(action: TagAction, Path((_, synonym_id)): Path<(String, i64)>) -> Result<Response, WebError> {
    EditTagSynonyms::new(action.ctx.actor()).check()?;

    let synonym = load_synonym(&action, synonym_id).await?;
    let TagAction { ctx, tag, .. } = action;

    Ok(edit_synonym_form(ctx, tag, &synonym, synonym.synonym.clone(), FieldErrors::new()).into_response())
}

#[debug_handler(state = AppState)]
pub async fn update_synonym(
    action: TagAction,
    Path((_, synonym_id)): Path<(String, i64)>,
    HtmlForm(data): HtmlForm<SynonymForm>,
) -> Result<Response, WebError> {
    EditTagSynonyms::new(action.ctx.actor()).check()?;

    let existing = load_synonym(&action, synonym_id).await?;
    let mut conn = action.state.pool.acquire().await?;
    let mut errors = synonyms::synonym_problems(&data.synonym, Some(synonym_id), &mut conn).await?;

    if errors.is_empty() {
        match synonyms::update_synonym(synonym_id, &data.synonym, action.ctx.user_id(), &mut *conn).await {
            Ok(_) => {}
            Err(CoreError::Validation(conflict)) => errors = conflict,
            Err(err) => return Err(err.into()),
        }
    }

    if !errors.is_empty() {
        let form = edit_synonym_form(action.ctx.clone(), action.tag.clone(), &existing, data.synonym, errors);
        return Ok(unprocessable(form));
    }

    let flash = format!("Das Synonym „{}“ wurde gespeichert.", data.synonym);
    action.invalidate_tag_page().await;
    action
        .redirect(&flash, &paths::show_tag_path(&action.ctx.config, &action.tag))
        .await
}

#[debug_handler(state = AppState)]
pub async fn delete_synonym(
    action: TagAction,
    Path((_, synonym_id)): Path<(String, i64)>,
    HtmlForm(data): HtmlForm<DeleteForm>,
) -> Result<Response, WebError> {
    EditTagSynonyms::new(action.ctx.actor()).check()?;

    let synonym = load_synonym(&action, synonym_id).await?;
    let tag = &action.tag;

    if !data.confirmed() {
        return Ok(ConfirmDeleteTpl {
            title: format!("Synonym „{}“ löschen", synonym.synonym),
            question: format!(
                "Soll das Synonym „{}“ des Tags „{}“ wirklich gelöscht werden?",
                synonym.synonym, tag.tag_name
            ),
            details: format!(
                "„{}“ wird beim Schreiben dann nicht mehr als „{}“ erkannt.",
                synonym.synonym, tag.tag_name
            ),
            action_url: paths::delete_synonym_path(&action.ctx.config, tag, &synonym),
            cancel_url: paths::show_tag_path(&action.ctx.config, tag),
            submit: format!("Synonym „{}“ löschen", synonym.synonym),
            ctx: action.ctx.clone(),
        }
        .into_response());
    }

    synonyms::delete_synonym(&synonym, action.ctx.user_id(), &action.state.pool).await?;

    let flash = format!("Das Synonym „{}“ wurde gelöscht.", synonym.synonym);
    action.invalidate_tag_page().await;
    action
        .redirect(&flash, &paths::show_tag_path(&action.ctx.config, tag))
        .await
}

fn unprocessable(template: impl IntoResponse) -> Response {
    (StatusCode::UNPROCESSABLE_ENTITY, template).into_response()
}

fn size_step(count: i64, min: i64, max: i64) -> u8 {
    let span = (max - min + 1).max(1) as f64;

    if span <= 1.0 {
        return 1;
    }

    let position = ((count - min + 1).max(1) as f64).ln() / span.ln();
    (1.0 + (position * 3.0).round()).clamp(1.0, 4.0) as u8
}
