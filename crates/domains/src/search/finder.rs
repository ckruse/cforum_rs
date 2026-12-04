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

use cf_core::CoreError;
use cf_query_builder::{self as sql, SelectStatement};
use jiff_sqlx::DateTime;
use sqlx::PgConnection;

use super::SEARCH_DICT;
use super::query::{Query, Terms};
use crate::accounts::HasAvatar;
use crate::pagination::checked_page_count;

pub const START_SEL: char = '\u{E000}';
pub const STOP_SEL: char = '\u{E001}';

const AUTHOR_DICT: &str = "simple";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    Relevance,
    Date,
}

#[derive(Debug, Clone)]
pub struct Filter {
    pub query: Query,
    pub sections: Vec<i32>,
    pub start: Option<DateTime>,
    pub end: Option<DateTime>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct Hit {
    pub search_document_id: i64,
    pub url: String,
    pub title: String,
    pub author: String,
    pub user_id: Option<i64>,
    pub avatar_file_name: Option<String>,
    pub avatar_updated_at: Option<DateTime>,
    pub document_created: Option<DateTime>,
    pub tags: Vec<String>,
    pub content: String,
    pub forum_id: Option<i64>,
    pub section: String,
    pub headline_all: Option<String>,
    pub headline_title: Option<String>,
    pub headline_content: Option<String>,
    pub headline_author: Option<String>,
}

impl HasAvatar for Hit {
    fn user_id(&self) -> i64 {
        self.user_id.unwrap_or_default()
    }

    fn avatar_file_name(&self) -> Option<&str> {
        self.avatar_file_name.as_deref()
    }

    fn avatar_updated_at(&self) -> Option<&DateTime> {
        self.avatar_updated_at.as_ref()
    }
}

#[derive(Debug)]
pub struct SearchPage {
    pub hits: Vec<Hit>,
    pub total: i64,
    pub pages: i64,
}

fn like_pattern(text: &str) -> String {
    format!("%{}%", sql::escape_like(text))
}

fn tsquery_condition(vector: &str, dict: &str) -> String {
    format!("{vector} @@ to_tsquery('{dict}', $n)")
}

fn text_conditions(
    query: SelectStatement,
    terms: &Terms,
    vector: &str,
    dict: &str,
    phrase_field: Option<&str>,
) -> Result<SelectStatement, CoreError> {
    if terms.is_empty() {
        return Ok(query);
    }

    let mut query =
        query.and_where_with_args(sql::assert_sql_safe(tsquery_condition(vector, dict)), vec![terms.tsquery()])?;

    let Some(field) = phrase_field else {
        return Ok(query);
    };

    for term in terms.include.iter().filter(|term| term.phrase) {
        query = query
            .and_where_with_args(sql::assert_sql_safe(format!("{field} ILIKE $n")), vec![like_pattern(&term.text)])?;
    }

    for term in terms.exclude.iter().filter(|term| term.phrase) {
        query = query.and_where_with_args(
            sql::assert_sql_safe(format!("{field} NOT ILIKE $n")),
            vec![like_pattern(&term.text)],
        )?;
    }

    Ok(query)
}

fn lowercase_tags(terms: &[super::query::Term]) -> Vec<String> {
    terms.iter().map(|term| term.text.to_lowercase()).collect()
}

pub fn apply_conditions(query: SelectStatement, filter: &Filter, alias: &str) -> Result<SelectStatement, CoreError> {
    let q = &filter.query;
    let document = format!("{alias}.title || E'\\n' || {alias}.content");
    let title = format!("{alias}.title");
    let content = format!("{alias}.content");

    let query = text_conditions(query, &q.all, &format!("{alias}.ts_document"), SEARCH_DICT, Some(&document))?;
    let query = text_conditions(query, &q.title, &format!("{alias}.ts_title"), SEARCH_DICT, Some(&title))?;
    let query = text_conditions(query, &q.content, &format!("{alias}.ts_content"), SEARCH_DICT, Some(&content))?;
    let mut query = text_conditions(query, &q.author, &format!("{alias}.ts_author"), AUTHOR_DICT, None)?;

    if !q.tags.is_empty() {
        query = query
            .and_where_with_args(
                sql::assert_sql_safe(format!("{alias}.tags @> $n::text[]")),
                vec![lowercase_tags(&q.tags.include)],
            )?
            .and_where_with_args(
                sql::assert_sql_safe(format!("NOT {alias}.tags && $n::text[]")),
                vec![lowercase_tags(&q.tags.exclude)],
            )?;
    }

    if let Some(start) = filter.start {
        query =
            query.and_where_with_args(sql::assert_sql_safe(format!("{alias}.document_created >= $n")), vec![start])?;
    }

    if let Some(end) = filter.end {
        query = query.and_where_with_args(sql::assert_sql_safe(format!("{alias}.document_created < $n")), vec![end])?;
    }

    let query = query.and_where_with_args(
        sql::assert_sql_safe(format!("{alias}.search_section_id = ANY($n)")),
        vec![filter.sections.clone()],
    )?;

    Ok(query)
}

fn rank(query: &Query, alias: &str) -> (String, Vec<String>) {
    let mut rank = format!("{alias}.relevance");
    let mut args = Vec::new();

    for (terms, vector, dict) in [
        (&query.all, "ts_document", SEARCH_DICT),
        (&query.title, "ts_title", SEARCH_DICT),
        (&query.content, "ts_content", SEARCH_DICT),
        (&query.author, "ts_author", AUTHOR_DICT),
    ] {
        if !terms.is_empty() {
            rank.push_str(&format!(" + ts_rank_cd({alias}.{vector}, to_tsquery('{dict}', $n), 32)"));
            args.push(terms.tsquery());
        }
    }

    (rank, args)
}

fn select_headline(
    query: SelectStatement,
    terms: &Terms,
    dict: &str,
    text: &str,
    name: &str,
) -> Result<SelectStatement, CoreError> {
    if terms.is_empty() {
        return Ok(query.select(sql::assert_sql_safe(format!("NULL::text AS {name}"))));
    }

    let headline = format!(
        "ts_headline('{dict}', {text}, to_tsquery('{dict}', $n), 'MaxFragments=3, StartSel={START_SEL}, \
         StopSel={STOP_SEL}') AS {name}"
    );

    Ok(query.select_with_args(sql::assert_sql_safe(headline), vec![terms.tsquery()])?)
}

#[tracing::instrument(name = "search.search", skip_all)]
pub async fn search(
    filter: &Filter,
    order: Order,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<SearchPage>, CoreError> {
    let total: i64 = apply_conditions(sql::select().select("COUNT(*)").from("search_documents d"), filter, "d")?
        .into_query_scalar()
        .fetch_one(&mut *db)
        .await?;

    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let q = &filter.query;
    let (rank_sql, rank_args) = rank(q, "d");

    let page_query = apply_conditions(
        sql::select()
            .select("d.search_document_id")
            .select("d.document_created")
            .select_with_args(sql::assert_sql_safe(format!("{rank_sql} AS rank")), rank_args)?
            .from("search_documents d"),
        filter,
        "d",
    )?;

    let (page_order, outer_order) = match order {
        Order::Relevance => ("rank DESC", "p.rank DESC"),
        Order::Date => ("document_created DESC NULLS LAST", "p.document_created DESC NULLS LAST"),
    };

    let page_query = page_query
        .order_by(page_order)
        .order_by("search_document_id DESC")
        .limit(per_page)
        .offset((page - 1) * per_page);

    let query = sql::select()
        .with_cte("page", page_query)?
        .select("d.search_document_id")
        .select("d.url")
        .select("d.title")
        .select("d.author")
        .select("d.user_id")
        .select("u.avatar_file_name")
        .select("u.avatar_updated_at")
        .select("d.document_created")
        .select("d.tags")
        .select("d.content")
        .select("d.forum_id")
        .select("s.name AS section")
        .from("page p")
        .inner_join("search_documents d", "d.search_document_id = p.search_document_id")
        .inner_join("search_sections s", "s.search_section_id = d.search_section_id")
        .left_join("users u", "u.user_id = d.user_id");

    let query =
        select_headline(query, &q.all, SEARCH_DICT, "d.author || ' ' || d.title || ' ' || d.content", "headline_all")?;
    let query = select_headline(query, &q.title, SEARCH_DICT, "d.title", "headline_title")?;
    let query = select_headline(query, &q.content, SEARCH_DICT, "d.content", "headline_content")?;
    let query = select_headline(query, &q.author, AUTHOR_DICT, "d.author", "headline_author")?;

    let hits: Vec<Hit> = query
        .order_by(outer_order)
        .order_by("p.search_document_id DESC")
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    Ok(Some(SearchPage { hits, total, pages }))
}
