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
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::accounts::{self, AdminColumn, AdminListedUser, AdminUserData, User};
use cf_domains::auditing::Act;
use cf_domains::badges::{self, ListedBadge, UserGrant};
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::paths;
use crate::view_options::ViewOptions;
use crate::views::admin::{AdminSubnav, user_sort_headers};
use crate::views::users::SortHeader;

const USERS_PER_PAGE: i64 = 50;
const ON: &str = "true";
const OFF: &str = "false";

fn users_subnav(ctx: &Ctx) -> AdminSubnav {
    AdminSubnav::new(ctx).with_action("Neuer Benutzer", domain_paths::admin_new_user_url(&ctx.config))
}

#[derive(Debug, Default, Deserialize)]
pub struct IndexParams {
    #[serde(default)]
    s: String,
    #[serde(default)]
    sort: AdminColumn,
    #[serde(default)]
    dir: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/users/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    term: String,
    total: i64,
    headers: Vec<SortHeader>,
    users: Vec<AdminListedUser>,
    page_links: Vec<PageLink>,
}

impl IndexTpl {
    fn own(&self, user: &AdminListedUser) -> bool {
        self.ctx.user_id() == Some(user.user_id)
    }
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    _: Admin,
    Query(params): Query<IndexParams>,
) -> Result<impl IntoResponse, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let term = params.s.trim().to_owned();
    let descending = params.dir == "desc";
    let search = if term.is_empty() { None } else { Some(term.as_str()) };

    let mut conn = state.pool.acquire().await?;
    let users = accounts::list_admin_users(search, params.sort, descending, page, USERS_PER_PAGE, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let dir = if descending { "desc" } else { "asc" };
    let page_links = helpers::pagination(
        page,
        users.pages,
        &domain_paths::admin_users_url(&ctx.config),
        &ctx.url_flags,
        &[("s", search), ("sort", Some(params.sort.as_str())), ("dir", Some(dir))],
    );

    Ok(IndexTpl {
        title: "Benutzer verwalten",
        subnav: users_subnav(&ctx),
        headers: user_sort_headers(&ctx, &term, params.sort, descending),
        total: users.total,
        users: users.users,
        page_links,
        term,
        ctx,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct UserForm {
    #[serde(default)]
    username: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    admin: Vec<String>,
    #[serde(default)]
    active: Vec<String>,
    #[serde(default)]
    protected: Vec<String>,
    #[serde(default)]
    password: String,
    #[serde(default)]
    password_confirmation: String,
}

fn checked(values: &[String]) -> bool {
    values.iter().any(|value| value == ON)
}

impl From<UserForm> for AdminUserData {
    fn from(form: UserForm) -> Self {
        Self {
            admin: checked(&form.admin),
            active: checked(&form.active),
            protected: checked(&form.protected),
            username: form.username,
            email: form.email,
            password: form.password,
            password_confirmation: form.password_confirmation,
        }
    }
}

const FIELDS: [(&str, &str); 4] = [
    ("username", "Benutzername"),
    ("email", "E-Mail-Adresse"),
    ("password", "Passwort"),
    ("password_confirmation", "Passwort-Bestätigung"),
];

#[derive(Template, WebTemplate)]
#[template(path = "admin/users/form.html.j2")]
struct FormTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    user: Option<User>,
    own: bool,
    action: String,
    username: String,
    email: String,
    admin: &'static str,
    active: &'static str,
    protected: &'static str,
    errors: FieldErrors,
    badges: Option<BadgeSection>,
}

struct BadgeSection {
    grants: Vec<UserGrant>,
    badges: Vec<ListedBadge>,
}

impl FormTpl {
    fn new(
        ctx: Ctx,
        user: Option<User>,
        own: bool,
        data: &AdminUserData,
        errors: FieldErrors,
        badges: Option<BadgeSection>,
    ) -> Self {
        let (title, action) = match &user {
            Some(user) => (
                format!("Benutzer „{}“ bearbeiten", user.username),
                domain_paths::admin_edit_user_url(&ctx.config, user.user_id),
            ),
            None => ("Neuer Benutzer".to_owned(), domain_paths::admin_users_url(&ctx.config)),
        };

        Self {
            title,
            subnav: users_subnav(&ctx),
            action,
            own,
            username: data.username.clone(),
            email: data.email.clone(),
            admin: if data.admin { ON } else { OFF },
            active: if data.active { ON } else { OFF },
            protected: if data.protected { ON } else { OFF },
            user,
            errors,
            badges,
            ctx,
        }
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("user_{name}")
    }

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        FIELDS
            .into_iter()
            .filter(|(name, _)| !self.errors.get(name).is_empty())
            .collect()
    }
}

fn user_data(user: &User) -> AdminUserData {
    AdminUserData {
        username: user.username.clone(),
        email: user.email.clone().unwrap_or_default(),
        admin: user.admin,
        active: user.active,
        protected: user.protected,
        password: String::new(),
        password_confirmation: String::new(),
    }
}

fn nick_denylist(ctx: &Ctx) -> &[String] {
    ctx.settings.nick_black_list.as_deref().unwrap_or_default()
}

async fn load_user(state: &AppState, user_id: i64) -> Result<User, WebError> {
    accounts::get_admin_user(user_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)
}

async fn badge_section(state: &AppState, user_id: i64) -> Result<BadgeSection, WebError> {
    let (grants, badges) =
        tokio::try_join!(badges::list_user_grants(user_id, &state.pool), badges::list_badges(&state.pool),)?;

    Ok(BadgeSection { grants, badges })
}

#[debug_handler]
pub async fn new(ctx: Ctx, _: Admin) -> Result<Response, WebError> {
    let data = AdminUserData {
        username: String::new(),
        email: String::new(),
        admin: false,
        active: true,
        protected: false,
        password: String::new(),
        password_confirmation: String::new(),
    };

    Ok(FormTpl::new(ctx, None, false, &data, FieldErrors::new(), None).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Form(form): Form<UserForm>,
) -> Result<Response, WebError> {
    let data = AdminUserData::from(form);
    let user = match accounts::create_admin_user(&data, nick_denylist(&ctx), Some(admin.user_id), &state.pool).await {
        Ok(user) => user,

        Err(CoreError::Validation(errors)) => {
            let page = FormTpl::new(ctx, None, false, &data, errors, None);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    session
        .insert("flash", format!("Der Benutzer „{}“ wurde angelegt.", user.username))
        .await?;

    Ok(Redirect::to(&domain_paths::admin_users_url(&ctx.config)).into_response())
}

#[debug_handler]
pub async fn edit(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    Path(user_id): Path<i64>,
) -> Result<Response, WebError> {
    let user = load_user(&state, user_id).await?;
    let data = user_data(&user);
    let own = admin.user_id == user.user_id;
    let badges = badge_section(&state, user.user_id).await?;

    Ok(FormTpl::new(ctx, Some(user), own, &data, FieldErrors::new(), Some(badges)).into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(user_id): Path<i64>,
    Form(form): Form<UserForm>,
) -> Result<Response, WebError> {
    let user = load_user(&state, user_id).await?;
    let own = admin.user_id == user.user_id;
    let data = AdminUserData::from(form);
    let result = accounts::update_admin_user(&user, &data, own, nick_denylist(&ctx), admin.user_id, &state.pool).await;

    let (updated, effects) = match result {
        Ok(updated) => updated,

        Err(CoreError::Validation(errors)) => {
            let badges = badge_section(&state, user.user_id).await?;
            let page = FormTpl::new(ctx, Some(user), own, &data, errors, Some(badges));
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    effects.apply(&state).await;

    if own && updated.session_version != user.session_version {
        session.insert("session_version", updated.session_version).await?;
    }

    session
        .insert("flash", format!("Der Benutzer „{}“ wurde gespeichert.", updated.username))
        .await?;

    Ok(Redirect::to(&domain_paths::admin_users_url(&ctx.config)).into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/users/delete.html.j2")]
struct DeleteTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    user: User,
    from_new_profiles: bool,
}

const FROM_NEW_PROFILES: &str = "new-profiles";

#[derive(Debug, Default, Deserialize)]
pub struct FromParams {
    #[serde(default)]
    from: Option<String>,
}

impl FromParams {
    fn new_profiles(&self) -> bool {
        self.from.as_deref() == Some(FROM_NEW_PROFILES)
    }
}

async fn deletable_user(state: &AppState, admin_id: i64, user_id: i64) -> Result<User, WebError> {
    if admin_id == user_id {
        return Err(WebError::Forbidden);
    }

    let user = load_user(state, user_id).await?;

    if user.protected {
        return Err(WebError::Forbidden);
    }

    Ok(user)
}

#[debug_handler]
pub async fn delete_confirm(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    Path(user_id): Path<i64>,
    Query(params): Query<FromParams>,
) -> Result<Response, WebError> {
    let user = deletable_user(&state, admin.user_id, user_id).await?;

    Ok(DeleteTpl {
        title: format!("Benutzerkonto „{}“ löschen", user.username),
        subnav: users_subnav(&ctx),
        from_new_profiles: params.new_profiles(),
        user,
        ctx,
    }
    .into_response())
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(user_id): Path<i64>,
    Form(params): Form<FromParams>,
) -> Result<Response, WebError> {
    let user = deletable_user(&state, admin.user_id, user_id).await?;

    let mut conn = state.pool.acquire().await?;
    accounts::delete_user(user.user_id, Act::Destroy, Some(admin.user_id), &mut conn)
        .await?
        .apply(&state)
        .await;

    session
        .insert("flash", format!("Das Benutzerkonto „{}“ wird gelöscht.", user.username))
        .await?;

    let back = if params.new_profiles() {
        domain_paths::admin_new_profiles_url(&ctx.config)
    } else {
        domain_paths::admin_users_url(&ctx.config)
    };

    Ok(Redirect::to(&back).into_response())
}

fn badges_redirect(ctx: &Ctx, user_id: i64) -> Response {
    Redirect::to(&format!("{}#user-badges", domain_paths::admin_edit_user_url(&ctx.config, user_id))).into_response()
}

async fn badge_name(state: &AppState, badge_id: i64) -> Result<String, WebError> {
    Ok(badges::get_badge(badge_id, &state.pool)
        .await?
        .map(|badge| badge.name)
        .unwrap_or_default())
}

#[derive(Debug, Deserialize)]
pub struct GrantForm {
    badge_id: i64,
}

#[debug_handler]
pub async fn grant_badge(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(user_id): Path<i64>,
    Form(form): Form<GrantForm>,
) -> Result<Response, WebError> {
    let user = load_user(&state, user_id).await?;
    let badge = badges::get_badge(form.badge_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let mut conn = state.pool.acquire().await?;
    badges::admin_grant_badge(&badge, user.user_id, admin.user_id, &ctx.config, &mut conn)
        .await?
        .apply(&state)
        .await;

    session
        .insert("flash", format!("Die Medaille „{}“ wurde vergeben.", badge.name))
        .await?;

    Ok(badges_redirect(&ctx, user.user_id))
}

#[derive(Debug, Deserialize)]
pub struct ActiveForm {
    active: bool,
}

#[debug_handler]
pub async fn set_badge_active(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path((user_id, badge_user_id)): Path<(i64, i64)>,
    Form(form): Form<ActiveForm>,
) -> Result<Response, WebError> {
    let user = load_user(&state, user_id).await?;
    let mut conn = state.pool.acquire().await?;

    let (badge_user, effects) =
        badges::set_grant_active(badge_user_id, user.user_id, form.active, admin.user_id, &mut conn)
            .await?
            .ok_or(WebError::NotFound)?;

    effects.apply(&state).await;

    let name = badge_name(&state, badge_user.badge_id).await?;
    let flash = if form.active {
        format!("Die Medaille „{name}“ wurde aktiviert.")
    } else {
        format!("Die Medaille „{name}“ wurde deaktiviert.")
    };

    session.insert("flash", flash).await?;

    Ok(badges_redirect(&ctx, user.user_id))
}

#[debug_handler]
pub async fn revoke_badge(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path((user_id, badge_user_id)): Path<(i64, i64)>,
) -> Result<Response, WebError> {
    let user = load_user(&state, user_id).await?;
    let mut conn = state.pool.acquire().await?;

    let (badge_user, effects) = badges::revoke_grant(badge_user_id, user.user_id, admin.user_id, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    effects.apply(&state).await;

    let name = badge_name(&state, badge_user.badge_id).await?;
    session
        .insert("flash", format!("Die Medaille „{name}“ wurde entfernt."))
        .await?;

    Ok(badges_redirect(&ctx, user.user_id))
}
