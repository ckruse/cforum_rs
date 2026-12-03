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
use axum::response::{IntoResponse, Response};
use axum_extra::extract::Query;
use cf_core::time::{today, utc_midnight};
use cf_core::validations::FieldErrors;
use cf_domains::search::finder::{self, Filter, Order};
use cf_domains::search::query;
use cf_domains::search::sections::SearchSection;
use cf_domains::{AppState, paths as domain_paths};
use jiff::ToSpan;
use serde::Deserialize;

use crate::error::WebError;
use crate::helpers::date_params::{date_param, parse_date};
use crate::helpers::{self, PageLink};
use crate::middlewares::context::Ctx;
use crate::robots;
use crate::search_filter::{TERM, visible_sections};
use crate::view_options::ViewOptions;
use crate::views::search::{HitView, hit_view};

const SEARCH_PER_PAGE: i64 = 50;

const SECTIONS: &str = "search[sections][]";
const START_DATE: &str = "search[start_date]";
const END_DATE: &str = "search[end_date]";
const ORDER: &str = "search[order]";

#[derive(Debug, Default, Deserialize)]
pub struct SearchParams {
    #[serde(rename = "search[term]")]
    term: Option<String>,
    #[serde(rename = "search[sections][]")]
    sections: Option<Vec<String>>,
    #[serde(rename = "search[start_date]")]
    start_date: Option<String>,
    #[serde(rename = "search[end_date]")]
    end_date: Option<String>,
    #[serde(rename = "search[order]")]
    order: Option<String>,
}

struct SearchForm {
    term: Option<String>,
    sections: Vec<i32>,
    start_date: String,
    end_date: String,
    order: Order,
    errors: FieldErrors,
}

impl SearchForm {
    fn parse(params: SearchParams, visible: &[Arc<SearchSection>]) -> Self {
        let mut errors = FieldErrors::new();
        let today = today();

        if params.term.as_deref().is_some_and(|term| term.trim().is_empty()) {
            errors.add(TERM, "muss ausgefüllt werden");
        }

        let sections = match params.sections {
            Some(requested) => visible
                .iter()
                .map(|section| section.search_section_id)
                .filter(|id| requested.iter().any(|value| value.trim() == id.to_string()))
                .collect(),
            None => visible
                .iter()
                .filter(|section| section.active_by_default)
                .map(|section| section.search_section_id)
                .collect(),
        };

        let start_date = date_param(params.start_date, today - 2.years(), START_DATE, &mut errors);
        let end_date = date_param(params.end_date, today, END_DATE, &mut errors);

        let order = match params.order.as_deref() {
            None | Some("relevance") => Order::Relevance,
            Some("date") => Order::Date,
            Some(_) => {
                errors.add(ORDER, "ist ungültig");
                Order::Relevance
            }
        };

        Self {
            term: params.term,
            sections,
            start_date,
            end_date,
            order,
            errors,
        }
    }

    fn filter(&self) -> Option<Filter> {
        if !self.errors.is_empty() {
            return None;
        }

        let term = self.term.as_deref()?;
        let start = parse_date(&self.start_date).ok()?.map(utc_midnight);
        let end = parse_date(&self.end_date)
            .ok()?
            .map(|date| utc_midnight(date.tomorrow().unwrap_or(date)));

        Some(Filter {
            query: query::parse(term),
            sections: self.sections.clone(),
            start,
            end,
        })
    }

    fn order_value(&self) -> &'static str {
        match self.order {
            Order::Relevance => "relevance",
            Order::Date => "date",
        }
    }
}

struct Results {
    total: i64,
    hits: Vec<HitView>,
}

#[derive(Template, WebTemplate)]
#[template(path = "search/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    form: SearchForm,
    sections: Vec<Arc<SearchSection>>,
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
        [
            (TERM, "Suchbegriff"),
            (START_DATE, "Start-Datum"),
            (END_DATE, "End-Datum"),
            (ORDER, "Sortierung"),
        ]
        .into_iter()
        .filter(|(name, _)| !self.form.errors.get(name).is_empty())
        .collect()
    }

    fn term(&self) -> &str {
        self.form.term.as_deref().unwrap_or_default()
    }

    fn checked(&self, section: &SearchSection) -> bool {
        self.form.sections.contains(&section.search_section_id)
    }
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Query(params): Query<SearchParams>,
) -> Result<Response, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let sections = visible_sections(&state, &ctx);
    let form = SearchForm::parse(params, &sections);
    let status = if form.errors.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };

    let mut results = None;
    let mut page_links = Vec::new();

    if let Some(filter) = form.filter() {
        let mut conn = state.pool.acquire().await?;
        let search_page = finder::search(&filter, form.order, page, SEARCH_PER_PAGE, &mut conn)
            .await?
            .ok_or(WebError::NotFound)?;

        let section_values = form.sections.iter().map(i32::to_string).collect::<Vec<_>>();
        let mut params = vec![(TERM, form.term.as_deref())];
        params.extend(section_values.iter().map(|value| (SECTIONS, Some(value.as_str()))));
        params.push((START_DATE, Some(form.start_date.as_str())));
        params.push((END_DATE, Some(form.end_date.as_str())));
        params.push((ORDER, Some(form.order_value())));

        let base_url = format!("{}#results", domain_paths::search_url(&ctx.config));
        page_links = helpers::pagination(page, search_page.pages, &base_url, &ctx.url_flags, &params);

        results = Some(Results {
            total: search_page.total,
            hits: search_page.hits.into_iter().map(|hit| hit_view(&ctx, hit)).collect(),
        });
    }

    Ok((
        status,
        robots::NOINDEX,
        IndexTpl {
            title: "Suche",
            form,
            sections,
            results,
            page_links,
            ctx,
        },
    )
        .into_response())
}
