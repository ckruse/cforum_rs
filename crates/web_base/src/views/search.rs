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

use cf_domains::paths as domain_paths;
use cf_domains::search::finder::{Hit, START_SEL, STOP_SEL};

use crate::middlewares::context::Ctx;
use crate::{helpers, paths};

#[cfg(test)]
mod tests;

const EXCERPT_WORDS: usize = 30;

pub struct Segment {
    pub text: String,
    pub mark: bool,
}

pub struct Headline {
    pub class: &'static str,
    pub segments: Vec<Segment>,
}

pub struct Plate {
    pub label: String,
    pub url: String,
}

pub struct Published {
    pub label: String,
    pub datetime: String,
}

pub struct HitView {
    pub url: String,
    pub title: String,
    pub author: String,
    pub avatar: Option<String>,
    pub plate: Plate,
    pub tags: Vec<String>,
    pub published: Option<Published>,
    pub headlines: Vec<Headline>,
    pub excerpt: String,
}

pub fn hit_view(ctx: &Ctx, hit: Hit) -> HitView {
    let avatar = if hit.user_id.is_some() {
        paths::avatar_url(&ctx.config, Some(&hit))
    } else {
        None
    };

    let forum = hit
        .forum_id
        .and_then(|forum_id| ctx.visible_forums.iter().find(|forum| forum.forum_id == forum_id));
    let plate = match forum {
        Some(forum) => Plate {
            label: forum.short_name.clone(),
            url: paths::forum_url(ctx, Some(forum)),
        },
        None => Plate {
            label: hit.section.clone(),
            url: domain_paths::cites_url(&ctx.config),
        },
    };

    let published = hit.document_created.as_ref().map(|created| Published {
        label: helpers::format_date(created, ctx.settings.date_format_search.as_deref()),
        datetime: helpers::iso_datetime(created),
    });

    let headlines = [
        ("headline-author", hit.headline_author.as_deref()),
        ("headline-title", hit.headline_title.as_deref()),
        ("headline-doc", hit.headline_all.as_deref()),
        ("headline-content", hit.headline_content.as_deref()),
    ]
    .into_iter()
    .filter_map(|(class, headline)| headline.and_then(segments).map(|segments| Headline { class, segments }))
    .collect();

    HitView {
        excerpt: truncate_words(&hit.content, EXCERPT_WORDS),
        url: hit.url,
        title: hit.title,
        author: hit.author,
        avatar,
        plate,
        tags: hit.tags,
        published,
        headlines,
    }
}

pub fn segments(headline: &str) -> Option<Vec<Segment>> {
    if !headline.contains(START_SEL) {
        return None;
    }

    let mut parts = headline.split(START_SEL);
    let mut segments = Vec::new();

    if let Some(first) = parts.next() {
        push_segment(&mut segments, first, false);
    }

    for part in parts {
        match part.split_once(STOP_SEL) {
            Some((marked, rest)) => {
                push_segment(&mut segments, marked, true);
                push_segment(&mut segments, rest, false);
            }
            None => push_segment(&mut segments, part, true),
        }
    }

    Some(segments)
}

fn push_segment(segments: &mut Vec<Segment>, text: &str, mark: bool) {
    if !text.is_empty() {
        segments.push(Segment {
            text: text.to_owned(),
            mark,
        });
    }
}

pub fn truncate_words(text: &str, count: usize) -> String {
    let mut words = 0;
    let mut in_word = false;
    let mut cut = None;

    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if in_word && words == count {
                cut = Some(i);
            }

            in_word = false;
        } else if !in_word {
            if let Some(cut) = cut {
                return format!("{}…", &text[..cut]);
            }

            in_word = true;
            words += 1;
        }
    }

    text.to_owned()
}
