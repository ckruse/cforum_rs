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
use cf_core::config::Config;
use cf_core::validations::{self, FieldErrors};
use cf_jobs::EnqueueOpts;
use cf_query_builder as sql;
use jiff_sqlx::DateTime;
use serde::Deserialize;
use sqlx::{Connection, PgConnection, PgExecutor};

use crate::effects::Effects;
use crate::live::LiveEvent;
use crate::pagination::checked_page_count;
use crate::push::{self, PushTarget};
use crate::settings::{self, Notify, Options};
use crate::{CountResult, paths};

mod priv_message_mailer_job;

#[cfg(test)]
mod tests;

pub use priv_message_mailer_job::PrivMessageMailerJob;

pub const MAX_SUBJECT_LENGTH: usize = 250;

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct PrivMessage {
    pub priv_message_id: i64,
    pub thread_id: i64,

    pub sender_name: String,
    pub sender_id: Option<i64>,

    pub recipient_id: Option<i64>,
    pub recipient_name: String,

    pub owner_id: i64,

    pub is_read: bool,

    pub subject: String,
    pub body: String,

    pub created_at: DateTime,
    pub updated_at: DateTime,
}

impl PrivMessage {
    pub fn received(&self) -> bool {
        self.recipient_id == Some(self.owner_id)
    }

    pub fn partner_name(&self) -> &str {
        if self.received() {
            &self.sender_name
        } else {
            &self.recipient_name
        }
    }

    pub fn partner_id(&self) -> Option<i64> {
        if self.received() {
            self.sender_id
        } else {
            self.recipient_id
        }
    }

    pub fn answerable(&self) -> bool {
        self.received() && self.sender_id.is_some()
    }
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Conversation {
    pub priv_message_id: i64,
    pub thread_id: i64,
    pub subject: String,
    pub created_at: DateTime,
    pub partner_name: String,
    pub partner_id: Option<i64>,
    pub answerable: bool,
    pub messages: i64,
    pub unread: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Column {
    #[default]
    CreatedAt,
    Subject,
    Partner,
}

impl Column {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::CreatedAt => "created_at",
            Self::Subject => "subject",
            Self::Partner => "partner",
        }
    }

    fn order_expression(&self) -> &'static str {
        match self {
            Self::CreatedAt => "created_at",
            Self::Subject => "lower(subject)",
            Self::Partner => "lower(partner_name)",
        }
    }
}

#[derive(Debug)]
pub struct ConversationPage {
    pub conversations: Vec<Conversation>,
    pub total: i64,
    pub pages: i64,
}

const CONVERSATIONS: &str = r#"
    WITH latest AS (
        SELECT DISTINCT ON (thread_id)
            priv_message_id, thread_id, subject, created_at,
            CASE WHEN recipient_id = owner_id THEN sender_name ELSE recipient_name END AS partner_name,
            CASE WHEN recipient_id = owner_id THEN sender_id ELSE recipient_id END AS partner_id,
            (recipient_id = owner_id AND sender_id IS NOT NULL) AS answerable
        FROM priv_messages
        WHERE owner_id = $1
        ORDER BY thread_id, priv_message_id DESC
    ),
    stats AS (
        SELECT thread_id, COUNT(*) AS messages, bool_or(NOT is_read) AS unread
        FROM priv_messages
        WHERE owner_id = $1
        GROUP BY thread_id
    )
    SELECT
        l.priv_message_id, l.thread_id, l.subject, l.created_at, l.partner_name, l.partner_id,
        COALESCE(l.answerable, false) AS answerable, s.messages, s.unread
    FROM latest l
    JOIN stats s USING (thread_id)
    WHERE $2::text IS NULL OR l.partner_name = $2
"#;

pub async fn list_conversations(
    owner_id: i64,
    partner: Option<&str>,
    column: Column,
    descending: bool,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<ConversationPage>, CoreError> {
    let total = sqlx::query_scalar!(
        r#"
        SELECT COUNT(DISTINCT thread_id) AS "count!"
        FROM priv_messages
        WHERE
            owner_id = $1
            AND ($2::text IS NULL OR (CASE WHEN recipient_id = owner_id THEN sender_name ELSE recipient_name END) = $2)
        "#,
        owner_id,
        partner
    )
    .fetch_one(&mut *db)
    .await?;

    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let direction = if descending { "DESC" } else { "ASC" };
    let query = sql::assert_sql_safe(format!(
        "{CONVERSATIONS} ORDER BY {} {direction}, priv_message_id DESC LIMIT $3 OFFSET $4",
        column.order_expression()
    ));

    let conversations = sqlx::query_as(query)
        .bind(owner_id)
        .bind(partner)
        .bind(per_page)
        .bind((page - 1) * per_page)
        .fetch_all(&mut *db)
        .await?;

    Ok(Some(ConversationPage {
        conversations,
        total,
        pages,
    }))
}

pub async fn get_thread(
    owner_id: i64,
    thread_id: i64,
    ascending: bool,
    db: impl PgExecutor<'_>,
) -> Result<Vec<PrivMessage>, CoreError> {
    sqlx::query_as!(
        PrivMessage,
        r#"
        SELECT *
        FROM priv_messages
        WHERE owner_id = $1 AND thread_id = $2
        ORDER BY
            CASE WHEN $3 THEN created_at END ASC,
            CASE WHEN $3 THEN priv_message_id END ASC,
            CASE WHEN NOT $3 THEN created_at END DESC,
            CASE WHEN NOT $3 THEN priv_message_id END DESC
        "#,
        owner_id,
        thread_id,
        ascending
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get(
    owner_id: i64,
    priv_message_id: i64,
    db: impl PgExecutor<'_>,
) -> Result<Option<PrivMessage>, CoreError> {
    sqlx::query_as!(
        PrivMessage,
        "SELECT * FROM priv_messages WHERE owner_id = $1 AND priv_message_id = $2",
        owner_id,
        priv_message_id
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get_by_id(priv_message_id: i64, db: impl PgExecutor<'_>) -> Result<Option<PrivMessage>, CoreError> {
    sqlx::query_as!(PrivMessage, "SELECT * FROM priv_messages WHERE priv_message_id = $1", priv_message_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn mark_thread_read(owner_id: i64, thread_id: i64, db: impl PgExecutor<'_>) -> Result<u64, CoreError> {
    let result = sqlx::query!(
        r#"
        UPDATE priv_messages
        SET is_read = true, updated_at = NOW() AT TIME ZONE 'utc'
        WHERE owner_id = $1 AND thread_id = $2 AND NOT is_read
        "#,
        owner_id,
        thread_id
    )
    .execute(db)
    .await?;

    Ok(result.rows_affected())
}

pub async fn mark_unread(
    owner_id: i64,
    thread_id: i64,
    priv_message_id: i64,
    db: impl PgExecutor<'_>,
) -> Result<u64, CoreError> {
    let result = sqlx::query!(
        r#"
        UPDATE priv_messages
        SET is_read = false, updated_at = NOW() AT TIME ZONE 'utc'
        WHERE owner_id = $1 AND thread_id = $2 AND priv_message_id = $3
        "#,
        owner_id,
        thread_id,
        priv_message_id
    )
    .execute(db)
    .await?;

    Ok(result.rows_affected())
}

pub async fn delete(
    owner_id: i64,
    thread_id: i64,
    priv_message_id: i64,
    db: impl PgExecutor<'_>,
) -> Result<u64, CoreError> {
    let result = sqlx::query!(
        "DELETE FROM priv_messages WHERE owner_id = $1 AND thread_id = $2 AND priv_message_id = $3",
        owner_id,
        thread_id,
        priv_message_id
    )
    .execute(db)
    .await?;

    Ok(result.rows_affected())
}

pub async fn delete_thread(owner_id: i64, thread_id: i64, db: impl PgExecutor<'_>) -> Result<u64, CoreError> {
    let result = sqlx::query!("DELETE FROM priv_messages WHERE owner_id = $1 AND thread_id = $2", owner_id, thread_id)
        .execute(db)
        .await?;

    Ok(result.rows_affected())
}

#[derive(Debug, Clone)]
pub struct NewPrivMessage {
    pub sender_id: i64,
    pub sender_name: String,
    pub recipient_id: i64,
    pub recipient_name: String,
    pub subject: String,
    pub body: String,
    pub thread_id: Option<i64>,
}

#[derive(Debug, Clone, Copy)]
pub struct Created {
    pub thread_id: i64,
    pub own_id: i64,
    pub foreign_id: i64,
}

pub async fn create(
    mail: &NewPrivMessage,
    defaults: &Options,
    config: &Config,
    max_length: usize,
    db: &mut PgConnection,
) -> Result<(Created, Effects), CoreError> {
    validate(&mail.subject, &mail.body, mail.sender_id, Some(mail.recipient_id), max_length).into_result()?;

    let mut tx = db.begin().await?;

    let foreign = sqlx::query!(
        r#"
        INSERT INTO priv_messages
            (owner_id, sender_id, recipient_id, sender_name, recipient_name, subject, body, is_read, thread_id,
             created_at, updated_at)
        VALUES
            ($2, $1, $2, $3, $4, $5, $6, false, COALESCE($7, nextval('priv_messages_thread_id_seq')),
             NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING priv_message_id, thread_id
        "#,
        mail.sender_id,
        mail.recipient_id,
        mail.sender_name,
        mail.recipient_name,
        mail.subject,
        mail.body,
        mail.thread_id
    )
    .fetch_one(&mut *tx)
    .await?;

    let own_id = sqlx::query_scalar!(
        r#"
        INSERT INTO priv_messages
            (owner_id, sender_id, recipient_id, sender_name, recipient_name, subject, body, is_read, thread_id,
             created_at, updated_at)
        VALUES
            ($1, $1, $2, $3, $4, $5, $6, true, $7, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING priv_message_id
        "#,
        mail.sender_id,
        mail.recipient_id,
        mail.sender_name,
        mail.recipient_name,
        mail.subject,
        mail.body,
        foreign.thread_id
    )
    .fetch_one(&mut *tx)
    .await?;

    if wants_mail(mail.recipient_id, defaults, &mut tx).await? {
        let job = PrivMessageMailerJob {
            priv_message_id: foreign.priv_message_id,
        };

        cf_jobs::enqueue(job, EnqueueOpts::default(), &mut tx).await?;
    }

    push::enqueue(config, mail.recipient_id, PushTarget::PrivMessage(foreign.priv_message_id), &mut tx).await?;

    tx.commit().await?;

    let created = Created {
        thread_id: foreign.thread_id,
        own_id,
        foreign_id: foreign.priv_message_id,
    };

    let effects = Effects::new().notify(LiveEvent::PrivMessageCreated {
        user_id: mail.recipient_id,
        sender: mail.sender_name.clone(),
        subject: mail.subject.clone(),
        path: paths::mail_url(config, created.thread_id, created.foreign_id),
    });

    Ok((created, effects))
}

async fn wants_mail(user_id: i64, defaults: &Options, db: &mut PgConnection) -> Result<bool, CoreError> {
    let notify = match settings::load_user_settings(user_id, &mut *db).await? {
        Some(own) => own.options.0.notify_on_new_mail.or(defaults.notify_on_new_mail),
        None => defaults.notify_on_new_mail,
    };

    Ok(notify == Some(Notify::Email))
}

pub fn validate(
    subject: &str,
    body: &str,
    sender_id: i64,
    recipient_id: Option<i64>,
    max_length: usize,
) -> FieldErrors {
    let mut errors = FieldErrors::new();

    if recipient_id == Some(sender_id) {
        errors.add("recipient", "darf nicht Ihr eigenes Konto sein");
    }

    validations::required(&mut errors, "subject", Some(subject), "darf nicht leer sein");
    validations::max_length(
        &mut errors,
        "subject",
        Some(subject),
        MAX_SUBJECT_LENGTH,
        &format!("darf höchstens {MAX_SUBJECT_LENGTH} Zeichen lang sein"),
    );

    validations::required(&mut errors, "body", Some(body), "darf nicht leer sein");

    if max_length > 0 {
        validations::max_length(
            &mut errors,
            "body",
            Some(body),
            max_length,
            &format!("darf höchstens {max_length} Zeichen lang sein"),
        );
    }

    errors
}

pub fn answer_subject(subject: &str) -> String {
    if subject.starts_with("RE: ") {
        subject.to_owned()
    } else {
        format!("RE: {subject}")
    }
}

#[derive(Debug, Clone)]
pub struct Regarding {
    pub subject: String,
    pub author: String,
    pub user_id: Option<i64>,
    pub created_at: DateTime,
}

pub async fn regarding(
    message_id: i64,
    forum_ids: &[i64],
    view_all_forum_ids: &[i64],
    db: impl PgExecutor<'_>,
) -> Result<Option<Regarding>, CoreError> {
    sqlx::query_as!(
        Regarding,
        r#"
        SELECT m.subject, m.author, m.user_id, m.created_at
        FROM messages m
        WHERE
            m.message_id = $1
            AND m.forum_id = ANY($2)
            AND (
                m.forum_id = ANY($3)
                OR (
                    NOT m.draft
                    AND (NOT m.deleted OR NULLIF(m.flags->>'reason', '') IS NOT NULL)
                )
            )
        "#,
        message_id,
        forum_ids,
        view_all_forum_ids
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn count_mails(user_id: i64, db: impl PgExecutor<'_>) -> Result<CountResult, CoreError> {
    sqlx::query_as!(
        CountResult,
        r#"
        SELECT
            COUNT(*) FILTER(WHERE is_read = false) AS "unread!",
            COUNT(*) FILTER(WHERE is_read = true) AS "read!"
        FROM priv_messages
        WHERE owner_id = $1
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}
