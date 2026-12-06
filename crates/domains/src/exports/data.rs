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

use std::path::PathBuf;

use cf_core::CoreError;
use cf_core::config::Config;
use serde_json::Value;
use sqlx::PgConnection;

use crate::{accounts, articles, media};

pub(super) struct Section {
    pub name: &'static str,
    pub data: Value,
}

pub(super) struct ExportFile {
    pub archive_path: String,
    pub source: PathBuf,
}

pub(super) async fn sections(user_id: i64, db: &mut PgConnection) -> Result<Vec<Section>, CoreError> {
    Ok(vec![
        Section {
            name: "profile.json",
            data: profile(user_id, db).await?,
        },
        Section {
            name: "settings.json",
            data: settings(user_id, db).await?,
        },
        Section {
            name: "messages.json",
            data: messages(user_id, db).await?,
        },
        Section {
            name: "message_versions.json",
            data: message_versions(user_id, db).await?,
        },
        Section {
            name: "votes.json",
            data: votes(user_id, db).await?,
        },
        Section {
            name: "scores.json",
            data: scores(user_id, db).await?,
        },
        Section {
            name: "badges.json",
            data: badges(user_id, db).await?,
        },
        Section {
            name: "interesting_messages.json",
            data: interesting_messages(user_id, db).await?,
        },
        Section {
            name: "subscriptions.json",
            data: subscriptions(user_id, db).await?,
        },
        Section {
            name: "read_messages.json",
            data: read_messages(user_id, db).await?,
        },
        Section {
            name: "invisible_threads.json",
            data: invisible_threads(user_id, db).await?,
        },
        Section {
            name: "opened_closed_threads.json",
            data: opened_closed_threads(user_id, db).await?,
        },
        Section {
            name: "notifications.json",
            data: notifications(user_id, db).await?,
        },
        Section {
            name: "priv_messages.json",
            data: priv_messages(user_id, db).await?,
        },
        Section {
            name: "media.json",
            data: media_records(user_id, db).await?,
        },
        Section {
            name: "cites.json",
            data: cites(user_id, db).await?,
        },
        Section {
            name: "cite_votes.json",
            data: cite_votes(user_id, db).await?,
        },
        Section {
            name: "attendances.json",
            data: attendances(user_id, db).await?,
        },
        Section {
            name: "advent_calendar_days.json",
            data: advent_calendar_days(user_id, db).await?,
        },
        Section {
            name: "groups.json",
            data: groups(user_id, db).await?,
        },
        Section {
            name: "logins.json",
            data: logins(user_id, db).await?,
        },
        Section {
            name: "push_subscriptions.json",
            data: push_subscriptions(user_id, db).await?,
        },
        Section {
            name: "audit_log.json",
            data: audit_log(user_id, db).await?,
        },
        Section {
            name: "moderation.json",
            data: moderation(user_id, db).await?,
        },
    ])
}

pub(super) async fn files(user_id: i64, config: &Config, db: &mut PgConnection) -> Result<Vec<ExportFile>, CoreError> {
    let mut files = Vec::new();

    let avatar = sqlx::query_scalar!("SELECT avatar_file_name FROM users WHERE user_id = $1", user_id)
        .fetch_optional(&mut *db)
        .await?
        .flatten();

    if let Some(file_name) = avatar
        && let Some(source) = accounts::avatar_path(&config.avatar_dir, user_id, "original", &file_name)
    {
        files.push(ExportFile {
            archive_path: format!("avatar/{file_name}"),
            source,
        });
    }

    let media_files = sqlx::query_scalar!("SELECT filename FROM media WHERE owner_id = $1 ORDER BY medium_id", user_id)
        .fetch_all(&mut *db)
        .await?;

    for file_name in media_files {
        if let Some(source) = media::path(&config.media_dir, &file_name, None) {
            files.push(ExportFile {
                archive_path: format!("media/{file_name}"),
                source,
            });
        }
    }

    let thumbnails = sqlx::query!(
        r#"
        SELECT message_id, thumbnail AS "thumbnail!"
        FROM messages
        WHERE user_id = $1 AND thumbnail IS NOT NULL
        ORDER BY message_id
        "#,
        user_id
    )
    .fetch_all(&mut *db)
    .await?;

    for row in thumbnails {
        if let Some(source) = articles::thumbnail::path(&config.thumbnail_dir, row.message_id, &row.thumbnail) {
            files.push(ExportFile {
                archive_path: format!("thumbnails/{}/{}", row.message_id, row.thumbnail),
                source,
            });
        }
    }

    Ok(files)
}

async fn profile(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT row_to_json(u) AS "data!"
        FROM (
            SELECT
                user_id, username, email, unconfirmed_email, admin, active, created_at, updated_at, confirmed_at,
                confirmation_sent_at, reset_password_sent_at, email_change_sent_at, avatar_file_name,
                avatar_content_type, avatar_file_size, avatar_updated_at, score, activity, last_visit,
                inactivity_notification_sent_at
            FROM users
            WHERE user_id = $1
        ) u
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn settings(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.setting_id), '[]') AS "data!"
        FROM (
            SELECT s.setting_id, s.forum_id, f.slug AS forum_slug, s.options
            FROM settings s
            LEFT JOIN forums f USING (forum_id)
            WHERE s.user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn messages(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.message_id), '[]') AS "data!"
        FROM (
            SELECT
                m.message_id, m.thread_id, th.slug AS thread_slug, f.slug AS forum_slug, m.parent_id, m.created_at,
                m.updated_at, m.author, m.email, m.homepage, m.subject, m.content, m.format, m.problematic_site,
                m.excerpt, m.thumbnail, m.thumbnail_alt, m.upvotes, m.downvotes, m.deleted, m.draft, m.flags, m.ip,
                m.edit_author,
                COALESCE(
                    (
                        SELECT json_agg(tg.tag_name ORDER BY tg.tag_name)
                        FROM messages_tags mt
                        JOIN tags tg USING (tag_id)
                        WHERE mt.message_id = m.message_id
                    ),
                    '[]'
                ) AS tags
            FROM messages m
            JOIN threads th USING (thread_id)
            JOIN forums f ON f.forum_id = m.forum_id
            WHERE m.user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn message_versions(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.message_version_id), '[]') AS "data!"
        FROM (
            SELECT message_version_id, message_id, subject, content, author, created_at
            FROM message_versions
            WHERE user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn votes(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.vote_id), '[]') AS "data!"
        FROM (
            SELECT vote_id, message_id, vtype, created_at
            FROM votes
            WHERE user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn scores(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.score_id), '[]') AS "data!"
        FROM (
            SELECT score_id, vote_id, message_id, value, created_at
            FROM scores
            WHERE user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn badges(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.badge_user_id), '[]') AS "data!"
        FROM (
            SELECT
                bu.badge_user_id, b.name, b.slug, b.badge_type, b.badge_medal_type, bu.active, bu.created_at,
                bu.updated_at
            FROM badges_users bu
            JOIN badges b USING (badge_id)
            WHERE bu.user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn interesting_messages(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.interesting_message_id), '[]') AS "data!"
        FROM (
            SELECT interesting_message_id, message_id, created_at, updated_at
            FROM interesting_messages
            WHERE user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn subscriptions(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.subscription_id), '[]') AS "data!"
        FROM (
            SELECT subscription_id, message_id
            FROM subscriptions
            WHERE user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn read_messages(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(message_id ORDER BY message_id), '[]') AS "data!"
        FROM read_messages
        WHERE user_id = $1
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn invisible_threads(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(thread_id ORDER BY thread_id), '[]') AS "data!"
        FROM invisible_threads
        WHERE user_id = $1
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn opened_closed_threads(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.thread_id), '[]') AS "data!"
        FROM (
            SELECT thread_id, state
            FROM opened_closed_threads
            WHERE user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn notifications(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.notification_id), '[]') AS "data!"
        FROM (
            SELECT notification_id, subject, description, path, icon, oid, otype, is_read, created_at, updated_at
            FROM notifications
            WHERE recipient_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn priv_messages(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.priv_message_id), '[]') AS "data!"
        FROM (
            SELECT
                priv_message_id, thread_id, sender_id, sender_name, recipient_id, recipient_name, subject, body,
                is_read, created_at, updated_at
            FROM priv_messages
            WHERE owner_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn media_records(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.medium_id), '[]') AS "data!"
        FROM (
            SELECT medium_id, filename, orig_name, content_type, created_at, updated_at
            FROM media
            WHERE owner_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn cites(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.cite_id), '[]') AS "data!"
        FROM (
            SELECT
                cite_id, message_id, url, author, creator, cite, cite_date, archived, created_at, updated_at,
                user_id IS NOT DISTINCT FROM $1 AS is_author,
                creator_user_id IS NOT DISTINCT FROM $1 AS is_creator
            FROM cites
            WHERE user_id = $1 OR creator_user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn cite_votes(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.cite_vote_id), '[]') AS "data!"
        FROM (
            SELECT cite_vote_id, cite_id, vote_type, created_at, updated_at
            FROM cites_votes
            WHERE user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn attendances(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.attendee_id), '[]') AS "data!"
        FROM (
            SELECT
                a.attendee_id, a.event_id, e.name AS event_name, a.name, a.comment, a.starts_at, a.planned_start,
                a.planned_arrival, a.planned_leave, a.seats, a.created_at, a.updated_at
            FROM attendees a
            JOIN events e USING (event_id)
            WHERE a.user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn advent_calendar_days(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.id), '[]') AS "data!"
        FROM (
            SELECT id, date, subject, author, link, content, inserted_at, updated_at
            FROM advent_calendar_days
            WHERE user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn groups(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.group_id), '[]') AS "data!"
        FROM (
            SELECT g.group_id, g.name
            FROM groups_users gu
            JOIN groups g USING (group_id)
            WHERE gu.user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn logins(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.created_at), '[]') AS "data!"
        FROM (
            SELECT created_at, expires_at, replaced_at
            FROM remember_tokens
            WHERE user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn push_subscriptions(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.created_at), '[]') AS "data!"
        FROM (
            SELECT user_agent, created_at, last_used_at
            FROM push_subscriptions
            WHERE user_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn audit_log(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.auditing_id), '[]') AS "data!"
        FROM (
            SELECT auditing_id, relation, relid, act, created_at
            FROM auditing
            WHERE user_id = $1 OR (relation = 'users' AND relid = $1)
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn moderation(user_id: i64, db: &mut PgConnection) -> Result<Value, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT COALESCE(json_agg(t ORDER BY t.moderation_queue_entry_id), '[]') AS "data!"
        FROM (
            SELECT
                moderation_queue_entry_id, message_id, reason, custom_reason, duplicate_url, resolution,
                resolution_action, cleared, created_at, updated_at
            FROM moderation_queue
            WHERE closer_id = $1
        ) t
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}
