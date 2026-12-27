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
use cf_query_builder as sql;
use jiff_sqlx::DateTime;
use serde::Deserialize;
use sqlx::{PgConnection, PgExecutor};

use crate::CountResult;
use crate::pagination::checked_page_count;
use crate::push::{self, PushTarget};
use crate::settings::Notify;

const MAX_SUBJECT_LENGTH: usize = 250;

pub const MESSAGE_NOTIFICATION_TYPES: [ObjectType; 4] = [
    ObjectType::MessageAnswer,
    ObjectType::MessageCreate,
    ObjectType::MessageMention,
    ObjectType::ThreadMoved,
];

#[derive(Debug, Clone, Copy, Eq, PartialEq, sqlx::Type)]
#[sqlx(type_name = "varchar")]
pub enum ObjectType {
    #[sqlx(rename = "message:create-activity")]
    MessageCreate,
    #[sqlx(rename = "message:create-answer")]
    MessageAnswer,
    #[sqlx(rename = "message:mention")]
    MessageMention,
    #[sqlx(rename = "thread:moved")]
    ThreadMoved,
    #[sqlx(rename = "cite:create")]
    CiteCreate,
    #[sqlx(rename = "cite:destroy")]
    CiteDestroy,
    #[sqlx(rename = "badge")]
    Badge,
    #[sqlx(rename = "mails:create")]
    MailCreate,
    #[sqlx(rename = "review:year")]
    Review,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Notification {
    pub notification_id: i64,
    pub recipient_id: i64,

    pub subject: String,
    pub description: Option<String>,

    pub is_read: bool,
    pub path: String,
    pub icon: Option<String>,

    pub oid: i64,
    pub otype: ObjectType,

    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Column {
    #[default]
    CreatedAt,
    Subject,
}

impl Column {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::CreatedAt => "created_at",
            Self::Subject => "subject",
        }
    }
}

#[derive(Debug)]
pub struct NotificationPage {
    pub notifications: Vec<Notification>,
    pub total: i64,
    pub pages: i64,
}

pub async fn list_notifications(
    user_id: i64,
    column: Column,
    descending: bool,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<NotificationPage>, CoreError> {
    let total =
        sqlx::query_scalar!(r#"SELECT COUNT(*) AS "count!" FROM notifications WHERE recipient_id = $1"#, user_id)
            .fetch_one(&mut *db)
            .await?;

    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let direction = if descending {
        "DESC NULLS LAST"
    } else {
        "ASC NULLS FIRST"
    };

    let notifications = sql::select()
        .select("*")
        .from("notifications")
        .and_where_with_args("recipient_id = $n", vec![user_id])?
        .order_by(sql::assert_sql_safe(format!("{} {direction}", column.as_str())))
        .order_by("created_at DESC")
        .order_by("notification_id DESC")
        .limit(per_page)
        .offset((page - 1) * per_page)
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    Ok(Some(NotificationPage {
        notifications,
        total,
        pages,
    }))
}

pub async fn get_notification(
    user_id: i64,
    notification_id: i64,
    db: impl PgExecutor<'_>,
) -> Result<Option<Notification>, CoreError> {
    sqlx::query_as!(
        Notification,
        r#"
        SELECT notification_id, recipient_id, subject, description, is_read, path, icon, oid,
               otype AS "otype: ObjectType", created_at, updated_at
        FROM notifications
        WHERE recipient_id = $1 AND notification_id = $2
        "#,
        user_id,
        notification_id
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn mark_read(
    user_id: i64,
    notification_ids: Option<&[i64]>,
    is_read: bool,
    db: impl PgExecutor<'_>,
) -> Result<u64, CoreError> {
    let result = sqlx::query!(
        r#"
        UPDATE notifications
        SET is_read = $3, updated_at = NOW() AT TIME ZONE 'utc'
        WHERE recipient_id = $1 AND ($2::bigint[] IS NULL OR notification_id = ANY($2))
        "#,
        user_id,
        notification_ids as _,
        is_read
    )
    .execute(db)
    .await?;

    Ok(result.rows_affected())
}

pub async fn message_thread(
    user_id: i64,
    notification_id: i64,
    db: impl PgExecutor<'_>,
) -> Result<Option<(i64, String)>, CoreError> {
    let row = sqlx::query!(
        r#"
        SELECT messages.thread_id, messages.subject
        FROM notifications
        INNER JOIN messages ON messages.message_id = notifications.oid
        WHERE notifications.notification_id = $1
            AND notifications.recipient_id = $2
            AND notifications.otype = ANY($3::varchar[])
        "#,
        notification_id,
        user_id,
        &MESSAGE_NOTIFICATION_TYPES as _
    )
    .fetch_optional(db)
    .await?;

    Ok(row.map(|row| (row.thread_id, row.subject)))
}

pub async fn unread_thread_notification_ids(
    user_id: i64,
    thread_id: i64,
    db: impl PgExecutor<'_>,
) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT notifications.notification_id
        FROM notifications
        INNER JOIN messages ON messages.message_id = notifications.oid
        WHERE notifications.recipient_id = $1
            AND messages.thread_id = $2
            AND notifications.otype = ANY($3::varchar[])
            AND NOT notifications.is_read
        ORDER BY notifications.notification_id
        "#,
        user_id,
        thread_id,
        &MESSAGE_NOTIFICATION_TYPES as _
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn delete(user_id: i64, notification_ids: Option<&[i64]>, db: impl PgExecutor<'_>) -> Result<u64, CoreError> {
    let result = sqlx::query!(
        "DELETE FROM notifications WHERE recipient_id = $1 AND ($2::bigint[] IS NULL OR notification_id = ANY($2))",
        user_id,
        notification_ids as _
    )
    .execute(db)
    .await?;

    Ok(result.rows_affected())
}

pub async fn count_notifications(user_id: i64, db: impl PgExecutor<'_>) -> Result<CountResult, CoreError> {
    sqlx::query_as!(
        CountResult,
        r#"
        SELECT
            COUNT(*) FILTER(WHERE is_read = false) AS "unread!",
            COUNT(*) FILTER(WHERE is_read = true) AS "read!"
        FROM notifications
        WHERE
            recipient_id = $1
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub async fn delete_for_objects(
    user_id: i64,
    oids: &[i64],
    otypes: &[ObjectType],
    db: impl PgExecutor<'_>,
) -> Result<u64, CoreError> {
    if oids.is_empty() || otypes.is_empty() {
        return Ok(0);
    }

    let result = sqlx::query!(
        "DELETE FROM notifications WHERE recipient_id = $1 AND oid = ANY($2) AND otype = ANY($3::varchar[])",
        user_id,
        oids,
        otypes as _
    )
    .execute(db)
    .await?;

    Ok(result.rows_affected())
}

pub async fn delete_message_notifications(message_ids: &[i64], db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        WITH deleted AS (
            DELETE FROM notifications WHERE oid = ANY($1) AND otype = ANY($2) RETURNING recipient_id
        )
        SELECT DISTINCT recipient_id AS "recipient_id!" FROM deleted
        "#,
        message_ids,
        &MESSAGE_NOTIFICATION_TYPES as _
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn delete_forum_message_notifications(forum_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        WITH deleted AS (
            DELETE FROM notifications
            USING messages
            WHERE
                notifications.oid = messages.message_id
                AND notifications.otype = ANY($2)
                AND messages.forum_id = $1
            RETURNING notifications.recipient_id
        )
        SELECT DISTINCT recipient_id AS "recipient_id!" FROM deleted
        "#,
        forum_id,
        &MESSAGE_NOTIFICATION_TYPES as _
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn delete_for_forums(
    user_id: i64,
    forum_ids: &[i64],
    otypes: &[ObjectType],
    db: impl PgExecutor<'_>,
) -> Result<u64, CoreError> {
    if forum_ids.is_empty() || otypes.is_empty() {
        return Ok(0);
    }

    let result = sqlx::query!(
        r#"
        DELETE FROM notifications
        USING messages
        INNER JOIN threads USING (thread_id)
        WHERE
            notifications.recipient_id = $1
            AND notifications.otype = ANY($3::varchar[])
            AND notifications.oid = messages.message_id
            AND messages.forum_id = ANY($2)
            AND NOT threads.archived
            AND NOT messages.deleted
            AND NOT messages.draft
        "#,
        user_id,
        forum_ids,
        otypes as _
    )
    .execute(db)
    .await?;

    Ok(result.rows_affected())
}

pub async fn create(
    recipient_id: i64,
    subject: &str,
    path: &str,
    oid: i64,
    otype: ObjectType,
    config: &Config,
    db: &mut PgConnection,
) -> Result<i64, CoreError> {
    let subject = subject.chars().take(MAX_SUBJECT_LENGTH).collect::<String>();

    let notification_id = sqlx::query_scalar!(
        r#"
        INSERT INTO notifications (recipient_id, subject, path, oid, otype, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING notification_id
        "#,
        recipient_id,
        subject,
        path,
        oid,
        otype as _
    )
    .fetch_one(&mut *db)
    .await?;

    push::enqueue(config, recipient_id, PushTarget::Notification(notification_id), db).await?;

    Ok(notification_id)
}

pub async fn new_thread_watchers(db: impl PgExecutor<'_>) -> Result<Vec<(i64, Notify)>, CoreError> {
    let watchers = sqlx::query!(
        r#"
        SELECT s.user_id AS "user_id!", s.options
        FROM settings s
        INNER JOIN users u USING (user_id)
        WHERE
          u.active
          AND NOT u.in_deletion
          AND s.options->>'notify_on_new_thread' IN ('yes', 'email')
        ORDER BY s.user_id
        "#
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .filter_map(|row| Some((row.user_id, row.options.0.notify_on_new_thread?)))
    .collect();

    Ok(watchers)
}

pub async fn cite_watchers(
    creator_user_id: Option<i64>,
    db: impl PgExecutor<'_>,
) -> Result<Vec<(i64, Notify)>, CoreError> {
    let watchers = sqlx::query!(
        r#"
        SELECT s.user_id AS "user_id!", s.options
        FROM settings s
        INNER JOIN users u USING (user_id)
        WHERE
          u.active
          AND NOT u.in_deletion
          AND s.user_id IS DISTINCT FROM $1
          AND s.options->>'notify_on_cite' IN ('yes', 'email')
        ORDER BY s.user_id
        "#,
        creator_user_id
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .filter_map(|row| Some((row.user_id, row.options.0.notify_on_cite?)))
    .collect();

    Ok(watchers)
}

pub async fn subscribers(message_ids: &[i64], db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT DISTINCT user_id::bigint AS "user_id!"
        FROM subscriptions
        WHERE message_id = ANY($1::bigint[])
        ORDER BY 1
        "#,
        message_ids
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn thread_participants(thread_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT user_id::bigint AS "user_id!"
        FROM messages
        WHERE thread_id = $1 AND NOT deleted AND user_id IS NOT NULL
        UNION
        SELECT i.user_id::bigint
        FROM interesting_messages i
        JOIN messages m USING (message_id)
        WHERE m.thread_id = $1
        UNION
        SELECT s.user_id::bigint
        FROM subscriptions s
        JOIN messages m USING (message_id)
        WHERE m.thread_id = $1 AND s.user_id IS NOT NULL
        ORDER BY 1
        "#,
        thread_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}
