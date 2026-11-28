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
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum_extra::extract::Query;
use cf_core::time::{today, utc_midnight};
use cf_core::validations::FieldErrors;
use cf_domains::auditing::{self, AuditFilter};
use cf_domains::{AppState, paths as domain_paths};
use jiff::ToSpan;
use serde::Deserialize;

use crate::error::WebError;
use crate::helpers::date_params::{date_param, parse_date};
use crate::helpers::{self, PageLink};
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::view_options::ViewOptions;
use crate::views::admin::{AUDIT_OBJECTS, AdminSubnav, AuditRow, audit_rows};

const PER_PAGE: i64 = 50;
const DEFAULT_DAYS: i64 = 7;

const FROM: &str = "search[from]";
const TO: &str = "search[to]";
const OBJECTS: &str = "search[objects][]";

#[derive(Debug, Default, Deserialize)]
pub struct AuditParams {
    #[serde(rename = "search[from]")]
    from: Option<String>,
    #[serde(rename = "search[to]")]
    to: Option<String>,
    #[serde(rename = "search[objects][]", default)]
    objects: Vec<String>,
}

struct AuditForm {
    from: String,
    to: String,
    objects: Vec<&'static str>,
    errors: FieldErrors,
}

impl AuditForm {
    fn parse(params: AuditParams) -> Self {
        let mut errors = FieldErrors::new();
        let today = today();
        let from = date_param(params.from, today.saturating_sub((DEFAULT_DAYS - 1).days()), FROM, &mut errors);
        let to = date_param(params.to, today, TO, &mut errors);

        let objects = AUDIT_OBJECTS
            .iter()
            .map(|(value, _)| *value)
            .filter(|value| params.objects.iter().any(|object| object == value))
            .collect();

        Self {
            from,
            to,
            objects,
            errors,
        }
    }

    fn filter(&self) -> Option<AuditFilter> {
        if !self.errors.is_empty() {
            return None;
        }

        let from = parse_date(&self.from).ok()?.map(utc_midnight);
        let to = parse_date(&self.to)
            .ok()?
            .map(|date| utc_midnight(date.tomorrow().unwrap_or(date)));

        Some(AuditFilter {
            from,
            to,
            relations: self.objects.iter().map(|object| (*object).to_owned()).collect(),
        })
    }
}

struct AuditObjectOption {
    value: &'static str,
    label: &'static str,
    checked: bool,
}

struct Results {
    total: i64,
    rows: Vec<AuditRow>,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/audit/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    form: AuditForm,
    objects: Vec<AuditObjectOption>,
    results: Option<Results>,
    page_links: Vec<PageLink>,
}

impl IndexTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.form.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.replace('[', "_").replace(']', "")
    }

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        [(FROM, "Von"), (TO, "Bis")]
            .into_iter()
            .filter(|(name, _)| !self.form.errors.get(name).is_empty())
            .collect()
    }
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    _: Admin,
    Query(params): Query<AuditParams>,
) -> Result<Response, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let form = AuditForm::parse(params);
    let status = if form.errors.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };

    let mut results = None;
    let mut page_links = Vec::new();

    if let Some(filter) = form.filter() {
        let mut conn = state.pool.acquire().await?;
        let total = auditing::count_audit_entries(&filter, &mut *conn).await?;
        let pages = ((total + PER_PAGE - 1) / PER_PAGE).max(1);

        if page < 1 || page > pages {
            return Err(WebError::NotFound);
        }

        let entries = auditing::list_audit_entries(&filter, PER_PAGE, (page - 1) * PER_PAGE, &mut *conn).await?;

        let mut params = vec![(FROM, Some(form.from.as_str())), (TO, Some(form.to.as_str()))];
        params.extend(form.objects.iter().map(|object| (OBJECTS, Some(*object))));

        let base_url = domain_paths::admin_audit_url(&ctx.config);
        page_links = helpers::pagination(page, pages, &base_url, &ctx.url_flags, &params);

        results = Some(Results {
            total,
            rows: audit_rows(&ctx, &entries),
        });
    }

    let objects = AUDIT_OBJECTS
        .iter()
        .map(|(value, label)| AuditObjectOption {
            value,
            label,
            checked: form.objects.contains(value),
        })
        .collect();

    let tpl = IndexTpl {
        title: "Audit-Log",
        subnav: AdminSubnav::new(&ctx),
        form,
        objects,
        results,
        page_links,
        ctx,
    };

    Ok((status, tpl).into_response())
}
