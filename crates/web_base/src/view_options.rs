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
use std::sync::atomic::{AtomicU8, Ordering};

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{HeaderMap, header};
use cf_domains::settings::{SortThreads, StandardView};

use crate::error::WebError;
use crate::middlewares::context::Ctx;

#[cfg(test)]
mod tests;

pub const ORDER_COOKIE: &str = "cf_order";
pub const READMODE_COOKIE: &str = "cf_readmode";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dim {
    Order = 1,
    Readmode = 2,
    Page = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DimSet(u8);

impl DimSet {
    pub const EMPTY: Self = Self(0);

    pub const fn of(dims: &[Dim]) -> Self {
        let mut bits = 0;
        let mut i = 0;

        while i < dims.len() {
            bits |= dims[i] as u8;
            i += 1;
        }

        Self(bits)
    }

    pub fn contains(self, dim: Dim) -> bool {
        self.0 & dim as u8 != 0
    }

    pub fn is_subset(self, other: DimSet) -> bool {
        self.0 & !other.0 == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source<T> {
    Query(T),
    Cookie(T),
}

impl<T: Copy> Source<T> {
    fn value(self) -> T {
        match self {
            Source::Query(value) | Source::Cookie(value) => value,
        }
    }

    fn query(self) -> Option<T> {
        match self {
            Source::Query(value) => Some(value),
            Source::Cookie(_) => None,
        }
    }

    fn for_ctx(self, ctx: &Ctx) -> Option<T> {
        match self {
            Source::Query(value) => Some(value),
            Source::Cookie(value) => {
                if ctx.current_user.is_none() {
                    Some(value)
                } else {
                    None
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidPage;

#[derive(Debug, Clone)]
pub struct ViewOptions {
    order: Option<Source<SortThreads>>,
    readmode: Option<Source<StandardView>>,
    page: Result<Option<i64>, InvalidPage>,
    unknown_params: bool,
    read: Arc<AtomicU8>,
}

impl ViewOptions {
    pub fn parse(query: Option<&str>, headers: &HeaderMap) -> Self {
        let mut order = cookie(headers, ORDER_COOKIE).and_then(parse_order).map(Source::Cookie);
        let mut readmode = cookie(headers, READMODE_COOKIE)
            .filter(|value| !value.is_empty())
            .map(|value| Source::Cookie(parse_readmode(value)));
        let mut page = Ok(None);
        let mut unknown_params = false;

        let params = serde_urlencoded::from_str::<Vec<(String, String)>>(query.unwrap_or_default());

        match params {
            Ok(params) => {
                for (name, value) in params {
                    match name.as_str() {
                        "order" => {
                            if let Some(value) = parse_order(&value) {
                                order = Some(Source::Query(value));
                            }
                        }

                        "rm" => {
                            if !value.is_empty() {
                                readmode = Some(Source::Query(parse_readmode(&value)));
                            }
                        }

                        "p" => page = parse_page(&value),
                        _ => unknown_params = true,
                    }
                }
            }

            Err(_) => unknown_params = true,
        }

        Self {
            order,
            readmode,
            page,
            unknown_params,
            read: Arc::new(AtomicU8::new(0)),
        }
    }

    pub fn order(&self, ctx: &Ctx) -> Option<SortThreads> {
        self.mark(Dim::Order);
        self.order.and_then(|order| order.for_ctx(ctx))
    }

    pub fn readmode(&self, ctx: &Ctx) -> Option<StandardView> {
        self.mark(Dim::Readmode);
        self.readmode.and_then(|readmode| readmode.for_ctx(ctx))
    }

    pub fn page(&self) -> Result<Option<i64>, InvalidPage> {
        self.mark(Dim::Page);
        self.page
    }

    pub fn read_dims(&self) -> DimSet {
        DimSet(self.read.load(Ordering::Relaxed))
    }

    pub fn cacheable(&self) -> bool {
        !self.unknown_params && self.page.is_ok()
    }

    pub fn order_from_query(&self) -> Option<SortThreads> {
        self.order.and_then(Source::query)
    }

    pub fn readmode_from_query(&self) -> Option<StandardView> {
        self.readmode.and_then(Source::query)
    }

    pub fn has_view_query(&self) -> bool {
        self.order_from_query().is_some() || self.readmode_from_query().is_some()
    }

    pub fn variant(&self, dims: DimSet) -> String {
        let mut parts = Vec::with_capacity(3);

        if dims.contains(Dim::Order)
            && let Some(order) = self.order
        {
            parts.push(format!("order={}", order_str(order.value())));
        }

        if dims.contains(Dim::Readmode)
            && let Some(readmode) = self.readmode
        {
            parts.push(format!("rm={}", readmode_str(readmode.value())));
        }

        if dims.contains(Dim::Page)
            && let Ok(Some(page)) = self.page
        {
            parts.push(format!("p={page}"));
        }

        if parts.is_empty() {
            "_".to_owned()
        } else {
            parts.join("~")
        }
    }

    fn mark(&self, dim: Dim) {
        self.read.fetch_or(dim as u8, Ordering::Relaxed);
    }
}

impl<S: Send + Sync> FromRequestParts<S> for ViewOptions {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| WebError::Internal("view options missing".to_owned()))
    }
}

pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(cookie_name, _)| *cookie_name == name)
        .map(|(_, value)| value)
}

pub fn order_str(order: SortThreads) -> &'static str {
    match order {
        SortThreads::Ascending => "ascending",
        SortThreads::Descending => "descending",
        SortThreads::NewestFirst => "newest-first",
    }
}

pub fn readmode_str(readmode: StandardView) -> &'static str {
    match readmode {
        StandardView::ThreadView => "thread",
        StandardView::NestedView => "nested",
    }
}

fn parse_order(value: &str) -> Option<SortThreads> {
    match value {
        "ascending" => Some(SortThreads::Ascending),
        "descending" => Some(SortThreads::Descending),
        "newest-first" => Some(SortThreads::NewestFirst),
        _ => None,
    }
}

fn parse_readmode(value: &str) -> StandardView {
    match value {
        "nested" | "nested-view" => StandardView::NestedView,
        _ => StandardView::ThreadView,
    }
}

fn parse_page(value: &str) -> Result<Option<i64>, InvalidPage> {
    if value.is_empty() || value.starts_with('0') || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(InvalidPage);
    }

    match value.parse::<i64>() {
        Ok(1) => Ok(None),
        Ok(page) => Ok(Some(page)),
        Err(_) => Err(InvalidPage),
    }
}
