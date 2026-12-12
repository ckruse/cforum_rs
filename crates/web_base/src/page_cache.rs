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
use std::time::Duration;

use axum::response::Response;
use cf_domains::forums::Forum;
use cf_domains::page_cache::CachePolicy;
use cf_domains::paths::MONTHS;

use crate::middlewares::context::Ctx;
use crate::view_options::{Dim, DimSet};

#[cfg(test)]
mod tests;

pub const DEFAULT_TTL: Duration = Duration::from_secs(10 * 60);
pub const ARCHIVED_TTL: Duration = Duration::from_secs(24 * 60 * 60);
pub const ARCHIVED_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

pub const ARCHIVE_INDEX_POLICY: CachePolicy = CachePolicy {
    ttl: Some(ARCHIVED_TTL),
    max_age: None,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    Portal,
    ThreadList,
    Unanswered,
    Feed,
    ThreadFeed,
    ArchiveYears,
    ArchiveMonths,
    ArchiveThreads,
    Message,
    Tags,
    Tag,
    TagFeed,
    BlogIndex,
    BlogFeed,
    BlogArchiveMonth,
    BlogArticle,
    Help,
    Stats,
    Review,
    Other,
}

impl PageKind {
    pub fn classify_blog(path: &str) -> Self {
        let segments = path.trim_start_matches('/').split('/').collect::<Vec<_>>();

        match segments.as_slice() {
            [""] => PageKind::BlogIndex,
            ["feed", "atom" | "rss"] => PageKind::BlogFeed,
            ["archive"] => PageKind::ArchiveYears,
            ["tags"] => PageKind::Tags,
            ["tags", "new"] => PageKind::Other,
            ["tags", slug] if !slug.is_empty() => PageKind::Tag,
            [year, month] if is_year(year) && is_month(month) => PageKind::BlogArchiveMonth,
            [year, month, day, slug] if is_year(year) && is_month(month) && is_day(day) && !slug.is_empty() => {
                PageKind::BlogArticle
            }
            _ => PageKind::Other,
        }
    }

    pub fn classify(path: &str, forums: &[Arc<Forum>]) -> Self {
        let segments = path.trim_start_matches('/').split('/').collect::<Vec<_>>();

        match segments.as_slice() {
            ["help"] => return PageKind::Help,
            ["review", year] if is_year(year) => return PageKind::Review,
            ["tags"] => return PageKind::Tags,
            ["tags", "new"] => return PageKind::Other,
            ["tags", slug] if !slug.is_empty() => return PageKind::Tag,
            ["tags", slug, "feed.atom"] if !slug.is_empty() => return PageKind::TagFeed,
            ["tags", ..] => return PageKind::Other,
            _ => {}
        }

        let [forum, rest @ ..] = segments.as_slice() else {
            return PageKind::Other;
        };

        if forum.is_empty() && rest.is_empty() {
            return PageKind::Portal;
        }

        if *forum != "all" && !forums.iter().any(|f| f.slug == *forum) {
            return PageKind::Other;
        }

        match rest {
            [] | [""] => PageKind::ThreadList,
            ["unanswered"] => PageKind::Unanswered,
            ["stats"] => PageKind::Stats,
            ["feeds", "atom" | "rss"] => PageKind::Feed,
            ["feeds", "atom" | "rss", id] if is_number(id) => PageKind::ThreadFeed,
            ["archive"] => PageKind::ArchiveYears,
            [year] if is_year(year) => PageKind::ArchiveMonths,
            [year, month] if is_year(year) && is_month(month) => PageKind::ArchiveThreads,
            [year, month, day, slug, mid]
                if is_year(year) && is_month(month) && is_day(day) && !slug.is_empty() && is_number(mid) =>
            {
                PageKind::Message
            }
            _ => PageKind::Other,
        }
    }

    pub fn dims(self) -> DimSet {
        match self {
            PageKind::ThreadList | PageKind::Unanswered | PageKind::ArchiveThreads => {
                DimSet::of(&[Dim::Order, Dim::Page])
            }
            PageKind::Feed => DimSet::of(&[Dim::Order]),
            PageKind::Message => DimSet::of(&[Dim::Readmode]),
            PageKind::Tag | PageKind::BlogIndex | PageKind::BlogArchiveMonth => DimSet::of(&[Dim::Page]),
            PageKind::Portal
            | PageKind::BlogFeed
            | PageKind::BlogArticle
            | PageKind::Tags
            | PageKind::TagFeed
            | PageKind::ThreadFeed
            | PageKind::ArchiveYears
            | PageKind::ArchiveMonths
            | PageKind::Help
            | PageKind::Stats
            | PageKind::Review
            | PageKind::Other => DimSet::EMPTY,
        }
    }
}

fn is_number(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn is_year(value: &str) -> bool {
    value.len() == 4 && is_number(value)
}

fn is_month(value: &str) -> bool {
    MONTHS.contains(&value)
}

fn is_day(value: &str) -> bool {
    (1..=2).contains(&value.len()) && is_number(value)
}

pub fn thread_policy(archived: bool) -> CachePolicy {
    if archived {
        CachePolicy {
            ttl: Some(ARCHIVED_TTL),
            max_age: Some(ARCHIVED_MAX_AGE),
        }
    } else {
        CachePolicy {
            ttl: Some(DEFAULT_TTL),
            max_age: None,
        }
    }
}

pub fn cacheable(ctx: &Ctx, mut response: Response, policy: CachePolicy) -> Response {
    if ctx.current_user.is_none() && ctx.anonymous_uuid.is_none() {
        response.extensions_mut().insert(policy);
    }

    response
}
