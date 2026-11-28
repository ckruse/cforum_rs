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

use std::collections::{HashMap, HashSet};

use cf_core::CoreError;
use sqlx::PgExecutor;

#[cfg(test)]
mod tests;

pub async fn resolve_mentions(content: &str, db: impl PgExecutor<'_>) -> Result<Vec<(String, i64, bool)>, CoreError> {
    let candidates = cf_markdown::mention_candidates(content);

    if candidates.is_empty() {
        return Ok(vec![]);
    }

    let variants = candidates
        .iter()
        .map(|candidate| {
            name_variants(&candidate.text)
                .into_iter()
                .map(|name| name.to_lowercase())
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();

    let names = variants
        .iter()
        .flatten()
        .cloned()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();

    let users = sqlx::query!("SELECT user_id, username FROM users WHERE LOWER(username) = ANY($1)", &names)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(|user| (user.username.to_lowercase(), (user.user_id, user.username)))
        .collect::<HashMap<_, _>>();

    let mentions = candidates
        .iter()
        .zip(&variants)
        .filter_map(|(candidate, variants)| {
            let (user_id, username) = variants.iter().find_map(|name| users.get(name))?;
            Some((username.clone(), *user_id, candidate.in_quote))
        })
        .collect();

    Ok(mentions)
}

fn name_variants(text: &str) -> Vec<String> {
    let mut variants = vec![];
    let mut current = text.trim();

    while !current.is_empty() {
        variants.push(current.to_owned());
        current = shorten(current);
    }

    variants
}

fn shorten(name: &str) -> &str {
    let without_punctuation = name.trim_end_matches(|c| !is_word_char(c));

    if without_punctuation.len() != name.len() {
        without_punctuation
    } else {
        name.trim_end_matches(is_word_char).trim_end()
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
