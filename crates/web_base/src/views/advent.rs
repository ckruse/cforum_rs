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

use cf_core::config::Config;
pub use cf_domains::advent::DAYS;
use cf_domains::advent::Day;
use cf_domains::paths;
use jiff::civil::Date;

use crate::middlewares::context::Ctx;
use crate::views::message::markdown_config;

#[cfg(test)]
mod tests;

#[derive(Debug)]
pub struct CalendarDay {
    pub no: i8,
    pub kind: DayKind,
}

impl CalendarDay {
    pub fn css_class(&self) -> &'static str {
        match self.kind {
            DayKind::Open { .. } => "open",
            DayKind::Empty => "empty",
            DayKind::Upcoming => "upcoming",
        }
    }

    pub fn is_openable(&self) -> bool {
        !matches!(self.kind, DayKind::Upcoming)
    }
}

#[derive(Debug)]
pub enum DayKind {
    Open {
        id: i64,
        subject: String,
        link: Option<String>,
        author: String,
        content_html: Option<String>,
    },
    Empty,
    Upcoming,
}

#[derive(Debug)]
pub struct Teaser {
    pub year: i16,
    pub url: String,
    pub day: Option<i8>,
}

pub const TEASER_UNTIL_JANUARY: i8 = 6;

#[derive(Debug, PartialEq, Eq)]
pub struct TeaserWindow {
    pub year: i16,
    pub from: Date,
    pub until: Date,
    pub day: Option<i8>,
}

pub fn teaser_window(today: Date) -> Option<TeaserWindow> {
    let year = match (today.month(), today.day()) {
        (12, day) if day <= DAYS => {
            return Some(TeaserWindow {
                year: today.year(),
                from: today,
                until: today,
                day: Some(day),
            });
        }
        (12, _) => today.year(),
        (1, day) if day <= TEASER_UNTIL_JANUARY => today.year() - 1,
        _ => return None,
    };

    Some(TeaserWindow {
        year,
        from: Date::new(year, 12, 1).ok()?,
        until: Date::new(year, 12, DAYS).ok()?,
        day: None,
    })
}

pub fn teaser(config: &Config, window: TeaserWindow) -> Teaser {
    Teaser {
        year: window.year,
        url: paths::advent_year_url(config, window.year),
        day: window.day,
    }
}

pub fn markdown(ctx: &Ctx) -> cf_markdown::Config {
    cf_markdown::Config {
        header_start_index: 4,
        ..markdown_config(ctx)
    }
}

pub fn preview_html(ctx: &Ctx, content: &str) -> String {
    cf_markdown::render(content, &markdown(ctx), Some("preview"), &[])
}

pub fn calendar(markdown: &cf_markdown::Config, year: i16, days: &[Day], today: Date) -> Vec<CalendarDay> {
    (1..=DAYS)
        .filter_map(|no| {
            let date = Date::new(year, 12, no).ok()?;
            let kind = day_kind(markdown, year, no, date, days, today);

            Some(CalendarDay { no, kind })
        })
        .collect()
}

fn day_kind(markdown: &cf_markdown::Config, year: i16, no: i8, date: Date, days: &[Day], today: Date) -> DayKind {
    if date > today {
        return DayKind::Upcoming;
    }

    let Some(day) = days.iter().find(|day| day.date.to_jiff() == date) else {
        return DayKind::Empty;
    };

    let content_html = day
        .content
        .as_deref()
        .map(str::trim)
        .filter(|content| !content.is_empty())
        .map(|content| cf_markdown::render(content, markdown, Some(&format!("advent-{year}-{no}")), &[]));

    DayKind::Open {
        id: day.id,
        subject: day.subject.clone(),
        link: day.link.clone().filter(|link| !link.trim().is_empty()),
        author: day.author.clone(),
        content_html,
    }
}
