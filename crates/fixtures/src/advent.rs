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

use cf_domains::advent::Day;
use jiff::civil::Date;
use sqlx::{Acquire, Postgres};

#[derive(Debug, Default)]
pub struct AdventDayBuilder {
    date: Option<Date>,
    subject: Option<String>,
    content: Option<String>,
    link: Option<String>,
}

impl AdventDayBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn date(mut self, date: Date) -> Self {
        self.date = Some(date);
        self
    }

    pub fn subject(mut self, subject: &str) -> Self {
        self.subject = Some(subject.to_owned());
        self
    }

    pub fn content(mut self, content: &str) -> Self {
        self.content = Some(content.to_owned());
        self
    }

    pub fn link(mut self, link: &str) -> Self {
        self.link = Some(link.to_owned());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Day
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let id = super::next_id();
        let now = super::now();
        let date = self.date.expect("advent day fixture needs a date");

        cf_query_builder::insert()
            .table("advent_calendar_days")
            .set("date", jiff_sqlx::Date::from(date))
            .and_then(|q| q.set("subject", self.subject.unwrap_or_else(|| format!("subject-{id}"))))
            .and_then(|q| q.set("author", format!("author-{id}")))
            .and_then(|q| q.set("content", self.content))
            .and_then(|q| q.set("link", self.link))
            .and_then(|q| q.set("inserted_at", now))
            .and_then(|q| q.set("updated_at", now))
            .expect("failed to build advent day fixture")
            .returning("id, date, subject, author, user_id, link, content")
            .into_query_as::<Day>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert advent day fixture")
    }
}
