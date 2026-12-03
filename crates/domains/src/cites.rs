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

use std::sync::{Arc, LazyLock};

use cf_core::CoreError;
use cf_core::config::Config;
use cf_core::validations::{self, FieldErrors};
use cf_jobs::EnqueueOpts;
use jiff_sqlx::DateTime;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sqlx::{Acquire, PgConnection, PgExecutor};

use crate::accounts::Author;
use crate::auditing::{self, Act, Auditable};
use crate::effects::Effects;
use crate::messages::MessageWithThread;
use crate::paths;
use crate::profiles::MonthCount;
use crate::settings::Options;

mod archiver_job;
mod cite_notification_mailer_job;
mod index_cite_job;
mod notify_new_cite_job;
mod query;
mod reindex_cites_job;

#[cfg(test)]
mod tests;

pub use archiver_job::CiteArchiverJob;
pub use cite_notification_mailer_job::CiteNotificationMailerJob;
pub use index_cite_job::IndexCiteJob;
pub use notify_new_cite_job::NotifyNewCiteJob;
pub use query::CiteQuery;
pub use reindex_cites_job::ReindexCitesJob;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Cite {
    pub cite_id: i64,
    pub old_id: Option<i32>,
    pub user_id: Option<i64>,
    pub message_id: Option<i64>,
    pub url: String,
    pub author: String,

    pub creator: Option<String>,
    pub creator_user_id: Option<i64>,

    pub cite: String,
    pub created_at: DateTime,
    pub updated_at: DateTime,
    pub cite_date: DateTime,
    pub archived: bool,

    #[serde(skip)]
    #[sqlx(skip)]
    pub user: Option<Arc<Author>>,
    #[serde(skip)]
    #[sqlx(skip)]
    pub creator_user: Option<Arc<Author>>,
    #[serde(skip)]
    #[sqlx(skip)]
    pub message: Option<Arc<MessageWithThread>>,
    #[serde(skip)]
    #[sqlx(skip)]
    pub votes: Vec<CiteVote>,
}

impl Auditable for Cite {
    const RELATION: &'static str = "cites";

    fn audit_id(&self) -> i64 {
        self.cite_id
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        auditing::to_json(self)
    }
}

impl Cite {
    pub fn upvotes(&self) -> i64 {
        self.count_votes(CiteVoteType::Up)
    }

    pub fn downvotes(&self) -> i64 {
        self.count_votes(CiteVoteType::Down)
    }

    pub fn vote_of(&self, user_id: i64) -> Option<CiteVoteType> {
        self.votes
            .iter()
            .find(|v| v.user_id == user_id)
            .and_then(|v| v.vote_type)
    }

    fn count_votes(&self, vote_type: CiteVoteType) -> i64 {
        self.votes.iter().filter(|v| v.vote_type == Some(vote_type)).count() as i64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[repr(i32)]
pub enum CiteVoteType {
    Down = 0,
    Up = 1,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CiteVote {
    pub cite_vote_id: i64,
    pub cite_id: i64,
    pub user_id: i64,
    pub vote_type: Option<CiteVoteType>,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

pub const DEFAULT_CITES_LIMIT: i64 = 50;

#[derive(Debug)]
pub struct CitePage {
    pub cites: Vec<Cite>,
    pub total: i64,
    pub pages: i64,
    pub per_page: i64,
}

#[derive(Debug, Default)]
pub struct CiteInput {
    pub url: String,
    pub author: String,
    pub cite: String,
}

#[derive(Debug)]
pub struct CiteSource {
    pub message_id: i64,
    pub user_id: Option<i64>,
    pub author: String,
    pub created_at: DateTime,
}

#[derive(Debug)]
pub struct CiteChanges {
    pub input: CiteInput,
    pub creator: String,
}

#[derive(Debug)]
pub struct NewCite {
    pub input: CiteInput,
    pub creator: String,
    pub creator_user_id: i64,
}

static MESSAGE_PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\w-]+/\d{4,}/[a-z]{3}/\d{1,2}/[^/]+/(\d+)$").unwrap());

pub fn message_id_from_url(config: &Config, url: &str) -> Option<i64> {
    let path = url.strip_prefix(&paths::root_url(config))?;
    let path = path.split(['#', '?']).next()?;

    MESSAGE_PATH.captures(path)?.get(1)?.as_str().parse().ok()
}

pub async fn source(
    message_id: i64,
    forum_ids: &[i64],
    db: impl PgExecutor<'_>,
) -> Result<Option<CiteSource>, CoreError> {
    sqlx::query_as!(
        CiteSource,
        r#"
        SELECT m.message_id, m.user_id, m.author, m.created_at
        FROM messages m
        INNER JOIN threads t USING (thread_id)
        WHERE m.message_id = $1 AND t.forum_id = ANY($2) AND NOT m.deleted AND NOT m.draft
        "#,
        message_id,
        forum_ids
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn validate(
    input: &CiteInput,
    config: &Config,
    settings: &Options,
    forum_ids: &[i64],
    current_url: Option<&str>,
    db: impl PgExecutor<'_>,
) -> Result<(FieldErrors, Option<CiteSource>), CoreError> {
    let mut errors = FieldErrors::new();
    let mut source = None;
    let url = Some(input.url.as_str());
    let cite = Some(input.cite.as_str());
    let max = settings.max_message_length.unwrap_or(i64::MAX).max(0) as usize;

    if current_url != Some(input.url.as_str()) {
        validations::required(&mut errors, "url", url, "Bitte geben Sie eine URL an.");
        validations::url_format(
            &mut errors,
            "url",
            url,
            "Die URL muss mit http:// oder https:// beginnen.",
            "Die URL ist ungültig.",
        );

        if errors.is_empty()
            && let Some(message_id) = message_id_from_url(config, &input.url)
        {
            source = self::source(message_id, forum_ids, db).await?;

            if source.is_none() {
                errors.add("url", "Dieser Beitrag wurde nicht gefunden.");
            }
        }
    }

    if source.is_none() {
        validations::required(&mut errors, "author", Some(input.author.as_str()), "Bitte geben Sie einen Autor an.");
    }

    validations::required(&mut errors, "cite", cite, "Bitte geben Sie einen Zitattext an.");
    validations::max_length(
        &mut errors,
        "cite",
        cite,
        max,
        &format!("Der Zitattext darf höchstens {max} Zeichen lang sein."),
    );

    Ok((errors, source))
}

pub async fn get_cite(cite_id: i64, db: impl PgExecutor<'_>) -> Result<Option<Cite>, CoreError> {
    CiteQuery::new()
        .cite_id(cite_id)
        .build()?
        .into_query_as()
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn create(
    new: &NewCite,
    config: &Config,
    settings: &Options,
    forum_ids: &[i64],
    db: &mut PgConnection,
) -> Result<Cite, CoreError> {
    let mut tx = db.begin().await?;

    let (errors, source) = validate(&new.input, config, settings, forum_ids, None, &mut *tx).await?;
    errors.into_result()?;

    let (author, user_id, message_id, cite_date) = match &source {
        Some(source) => (source.author.as_str(), source.user_id, Some(source.message_id), Some(source.created_at)),
        None => (new.input.author.as_str(), None, None, None),
    };

    let cite: Cite = sqlx::query_as(
        r#"
        INSERT INTO cites (url, author, cite, creator, creator_user_id, user_id, message_id, cite_date, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, COALESCE($8, NOW() AT TIME ZONE 'utc'), NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING *
        "#,
    )
    .bind(&new.input.url)
    .bind(author)
    .bind(&new.input.cite)
    .bind(&new.creator)
    .bind(new.creator_user_id)
    .bind(user_id)
    .bind(message_id)
    .bind(cite_date)
    .fetch_one(&mut *tx)
    .await?;

    vote(cite.cite_id, new.creator_user_id, CiteVoteType::Up, &mut *tx).await?;
    auditing::audit(&cite, Act::Create, Some(new.creator_user_id), &mut tx).await?;

    let cite_id = cite.cite_id;
    cf_jobs::enqueue(IndexCiteJob { cite_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(NotifyNewCiteJob { cite_id }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    Ok(cite)
}

async fn validate_changes(
    changes: &CiteChanges,
    cite: &Cite,
    config: &Config,
    settings: &Options,
    forum_ids: &[i64],
    db: impl PgExecutor<'_>,
) -> Result<(FieldErrors, Option<CiteSource>), CoreError> {
    let (mut errors, source) = validate(&changes.input, config, settings, forum_ids, Some(&cite.url), db).await?;

    validations::required(
        &mut errors,
        "creator",
        Some(changes.creator.as_str()),
        "Bitte geben Sie an, wer das Zitat eingereicht hat.",
    );

    Ok((errors, source))
}

pub async fn update(
    cite: &Cite,
    changes: &CiteChanges,
    user_id: i64,
    config: &Config,
    settings: &Options,
    forum_ids: &[i64],
    db: &mut PgConnection,
) -> Result<Cite, CoreError> {
    let mut tx = db.begin().await?;

    let (errors, source) = validate_changes(changes, cite, config, settings, forum_ids, &mut *tx).await?;
    errors.into_result()?;

    let (author, cite_user_id, message_id, cite_date) = match &source {
        Some(source) => (source.author.as_str(), source.user_id, Some(source.message_id), source.created_at),
        None if changes.input.url == cite.url => {
            (changes.input.author.as_str(), cite.user_id, cite.message_id, cite.cite_date)
        }
        None => (changes.input.author.as_str(), None, None, cite.cite_date),
    };

    let updated: Cite = sqlx::query_as(
        r#"
        UPDATE cites
        SET url = $2, author = $3, creator = $4, cite = $5, user_id = $6, message_id = $7, cite_date = $8,
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE cite_id = $1
        RETURNING *
        "#,
    )
    .bind(cite.cite_id)
    .bind(&changes.input.url)
    .bind(author)
    .bind(&changes.creator)
    .bind(&changes.input.cite)
    .bind(cite_user_id)
    .bind(message_id)
    .bind(cite_date)
    .fetch_one(&mut *tx)
    .await?;

    auditing::audit(&updated, Act::Update, Some(user_id), &mut tx).await?;

    let cite_id = updated.cite_id;
    cf_jobs::enqueue(IndexCiteJob { cite_id }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    Ok(updated)
}

pub async fn delete(cite: &Cite, user_id: i64, db: &mut PgConnection) -> Result<Effects, CoreError> {
    let notified = remove(cite, Act::Destroy, Some(user_id), db).await?;

    Ok(Effects::new().counts_changed_for(notified))
}

async fn remove(cite: &Cite, act: Act, user_id: Option<i64>, db: &mut PgConnection) -> Result<Vec<i64>, CoreError> {
    let mut tx = db.begin().await?;

    auditing::audit(cite, act, user_id, &mut tx).await?;

    let notified = sqlx::query_scalar!(
        "DELETE FROM notifications WHERE oid = $1 AND otype = 'cite:create' RETURNING recipient_id",
        cite.cite_id
    )
    .fetch_all(&mut *tx)
    .await?;

    sqlx::query!("DELETE FROM cites WHERE cite_id = $1", cite.cite_id)
        .execute(&mut *tx)
        .await?;

    let cite_id = cite.cite_id;
    cf_jobs::enqueue(IndexCiteJob { cite_id }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    Ok(notified)
}

pub async fn vote(
    cite_id: i64,
    user_id: i64,
    vote_type: CiteVoteType,
    db: impl PgExecutor<'_>,
) -> Result<(), CoreError> {
    sqlx::query!(
        r#"
        INSERT INTO cites_votes (cite_id, user_id, vote_type, created_at, updated_at)
        VALUES ($1, $2, $3, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        ON CONFLICT (cite_id, user_id) DO UPDATE SET vote_type = EXCLUDED.vote_type, updated_at = EXCLUDED.updated_at
        "#,
        cite_id,
        user_id,
        vote_type as CiteVoteType
    )
    .execute(db)
    .await?;

    Ok(())
}

pub async fn withdraw_vote(
    cite_id: i64,
    user_id: i64,
    vote_type: CiteVoteType,
    db: impl PgExecutor<'_>,
) -> Result<(), CoreError> {
    sqlx::query!(
        "DELETE FROM cites_votes WHERE cite_id = $1 AND user_id = $2 AND vote_type = $3",
        cite_id,
        user_id,
        vote_type as CiteVoteType
    )
    .execute(db)
    .await?;

    Ok(())
}

pub async fn monthly_counts(months: i32, db: impl PgExecutor<'_>) -> Result<Vec<MonthCount>, CoreError> {
    sqlx::query_as!(
        MonthCount,
        r#"
        SELECT EXTRACT(YEAR FROM month)::int AS "year!", EXTRACT(MONTH FROM month)::int AS "month!", count AS "count!"
        FROM (
            SELECT date_trunc('month', c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'Europe/Berlin') AS month, COUNT(*) AS count
            FROM cites c
            WHERE
                c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'Europe/Berlin' >= date_trunc('month', now() AT TIME ZONE 'Europe/Berlin') - make_interval(months => $1 - 1)
            GROUP BY 1
        ) months
        ORDER BY month
        "#,
        months
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}
