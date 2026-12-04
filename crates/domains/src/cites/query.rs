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

use std::collections::HashMap;
use std::sync::Arc;

use cf_core::CoreError;
use cf_query_builder as sql;
use jiff_sqlx::DateTime;
use sqlx::{PgConnection, PgPool};

use super::{Cite, CitePage, CiteVote};
use crate::accounts;
use crate::messages::{self, MessageWithThread};
use crate::pagination::checked_page_count;

#[derive(Debug, Clone, Default)]
pub struct CiteQuery {
    cite_id: Option<i64>,
    archived: Option<bool>,
    not_voted_by: Option<i64>,
    created_before: Option<DateTime>,
    user_id: Option<i64>,
    with_votes: bool,
    with_users: bool,
    with_message: bool,
}

impl CiteQuery {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cite_id(mut self, cite_id: i64) -> Self {
        self.cite_id = Some(cite_id);
        self
    }

    pub fn archived(mut self, archived: bool) -> Self {
        self.archived = Some(archived);
        self
    }

    pub fn not_voted_by(mut self, user_id: i64) -> Self {
        self.not_voted_by = Some(user_id);
        self
    }

    pub fn created_before(mut self, created_before: DateTime) -> Self {
        self.created_before = Some(created_before);
        self
    }

    pub fn user_id(mut self, user_id: Option<i64>) -> Self {
        self.user_id = user_id;
        self
    }

    pub fn with_votes(mut self, with_votes: bool) -> Self {
        self.with_votes = with_votes;
        self
    }

    pub fn with_users(mut self, with_users: bool) -> Self {
        self.with_users = with_users;
        self
    }

    pub fn with_message(mut self, with_message: bool) -> Self {
        self.with_message = with_message;
        self
    }

    pub fn build(&self) -> Result<sql::SelectStatement, CoreError> {
        Ok(self.build_filtered()?.order_by("c.cite_id DESC"))
    }

    fn build_filtered(&self) -> Result<sql::SelectStatement, CoreError> {
        let mut query = sql::select().select("c.*").from("cites c");

        match self.archived {
            Some(true) => query = query.and_where("c.archived"),
            Some(false) => query = query.and_where("NOT c.archived"),
            None => {}
        }

        if let Some(cite_id) = self.cite_id {
            query = query.and_where_with_args("c.cite_id = $n", vec![cite_id])?;
        }

        if let Some(user_id) = self.not_voted_by {
            query = query.and_where_with_args(
                "NOT EXISTS (SELECT 1 FROM cites_votes v WHERE v.cite_id = c.cite_id AND v.user_id = $n)",
                vec![user_id],
            )?;
        }

        if let Some(created_before) = self.created_before {
            query = query.and_where_with_args("c.created_at < $n", vec![created_before])?;
        }

        Ok(query)
    }

    pub async fn fetch_optional(&self, db: &PgPool) -> Result<Option<Cite>, CoreError> {
        let cite: Option<Cite> = self.build()?.into_query_as().fetch_optional(db).await?;

        let Some(cite) = cite else {
            return Ok(None);
        };

        let mut cites = [cite];
        self.load_relations(&mut cites, db).await?;

        let [cite] = cites;
        Ok(Some(cite))
    }

    pub async fn fetch_all(&self, db: &PgPool) -> Result<Vec<Cite>, CoreError> {
        let mut cites: Vec<Cite> = self.build()?.into_query_as().fetch_all(db).await?;
        self.load_relations(&mut cites, db).await?;

        Ok(cites)
    }

    pub async fn count(&self, db: &PgPool) -> Result<i64, CoreError> {
        let count = sql::select()
            .with_cte("base", self.build_filtered()?)?
            .select("COUNT(*)")
            .from("base")
            .into_query_scalar()
            .fetch_one(db)
            .await?;

        Ok(count)
    }

    pub async fn fetch_page(
        &self,
        page: Option<i64>,
        per_page: i64,
        db: &PgPool,
    ) -> Result<Option<CitePage>, CoreError> {
        let page = page.unwrap_or(1);
        let total = self.count(db).await?;
        let Some(pages) = checked_page_count(total, per_page, page) else {
            return Ok(None);
        };

        let mut cites: Vec<Cite> = self
            .build()?
            .limit(per_page)
            .offset((page - 1) * per_page)
            .into_query_as()
            .fetch_all(db)
            .await?;

        self.load_relations(&mut cites, db).await?;

        Ok(Some(CitePage {
            cites,
            total,
            pages,
            per_page,
        }))
    }

    async fn load_relations(&self, cites: &mut [Cite], db: &PgPool) -> Result<(), CoreError> {
        if !self.with_votes && !self.with_users && !self.with_message {
            return Ok(());
        }

        let mut conn = db.acquire().await?;

        if self.with_votes {
            load_votes(cites, &mut conn).await?;
        }

        if self.with_users {
            load_users(cites, &mut conn).await?;
        }

        if self.with_message {
            load_messages(cites, self.user_id, &mut conn).await?;
        }

        Ok(())
    }
}

async fn load_votes(cites: &mut [Cite], db: &mut PgConnection) -> Result<(), CoreError> {
    let cite_ids = cites.iter().map(|c| c.cite_id).collect::<Vec<_>>();

    let votes =
        sqlx::query_as!(CiteVote, "SELECT * FROM cites_votes WHERE cite_id = ANY($1) ORDER BY cite_vote_id", &cite_ids)
            .fetch_all(db)
            .await?;

    let mut by_cite: HashMap<i64, Vec<CiteVote>> = HashMap::new();

    for vote in votes {
        by_cite.entry(vote.cite_id).or_default().push(vote);
    }

    for cite in cites.iter_mut() {
        cite.votes = by_cite.remove(&cite.cite_id).unwrap_or_default();
    }

    Ok(())
}

async fn load_users(cites: &mut [Cite], db: &mut PgConnection) -> Result<(), CoreError> {
    let mut user_ids = cites
        .iter()
        .flat_map(|c| [c.user_id, c.creator_user_id])
        .flatten()
        .collect::<Vec<_>>();
    user_ids.sort_unstable();
    user_ids.dedup();

    let authors = accounts::load_authors(&user_ids, db).await?;

    for cite in cites.iter_mut() {
        cite.user = cite.user_id.and_then(|id| authors.get(&id).cloned());
        cite.creator_user = cite.creator_user_id.and_then(|id| authors.get(&id).cloned());
    }

    Ok(())
}

async fn load_messages(cites: &mut [Cite], viewer: Option<i64>, db: &mut PgConnection) -> Result<(), CoreError> {
    let mut message_ids = cites.iter().filter_map(|c| c.message_id).collect::<Vec<_>>();
    message_ids.sort_unstable();
    message_ids.dedup();

    let messages: HashMap<i64, Arc<MessageWithThread>> = messages::load_with_threads(message_ids, viewer, db)
        .await?
        .into_iter()
        .map(|(id, message)| (id, Arc::new(message)))
        .collect();

    for cite in cites.iter_mut() {
        cite.message = cite.message_id.and_then(|id| messages.get(&id).cloned());
    }

    Ok(())
}
