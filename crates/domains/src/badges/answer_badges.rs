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
use sqlx::PgConnection;

use super::{grant_once, lock_users};

const ARCHAEOLOGIST_DORMANT_DAYS: i32 = 7;
const ARCHAEOLOGIST_SCORE: i32 = 2;
const QUICK_DRAW_MINUTES: i32 = 15;
const WELCOME_SCORE: i32 = 1;
const SELF_STARTER_SCORE: i32 = 1;

struct Answer {
    user_id: Option<i64>,
    answer: bool,
    score: i32,
    accepted: bool,
    root_user_id: Option<i64>,
    quick: bool,
    revived: bool,
    welcomes: bool,
}

pub(super) async fn grant_answer_badges(
    message_id: i64,
    config: &Config,
    db: &mut PgConnection,
) -> Result<Option<i64>, CoreError> {
    let answer = sqlx::query_as!(
        Answer,
        r#"
        SELECT
            m.user_id,
            (m.parent_id IS NOT NULL AND NOT m.deleted) AS "answer!",
            (m.upvotes - m.downvotes) AS "score!",
            (COALESCE(m.flags->>'accepted', 'no') = 'yes') AS "accepted!",
            r.user_id AS "root_user_id?",
            (m.created_at <= r.created_at + make_interval(mins => $2)) AS "quick!",
            COALESCE(
                m.created_at >= (
                    SELECT MAX(o.created_at)
                    FROM messages o
                    WHERE o.thread_id = m.thread_id
                      AND o.message_id <> m.message_id
                      AND NOT o.deleted
                      AND o.created_at < m.created_at
                ) + make_interval(days => $3),
                false
            ) AS "revived!",
            COALESCE(
                p.user_id IS NOT NULL
                AND p.user_id <> m.user_id
                AND NOT EXISTS (
                    SELECT 1
                    FROM messages e
                    WHERE e.user_id = p.user_id
                      AND (e.created_at, e.message_id) < (p.created_at, p.message_id)
                )
                AND NOT EXISTS (
                    SELECT 1
                    FROM messages s
                    WHERE s.parent_id = p.message_id
                      AND s.message_id <> m.message_id
                      AND NOT s.deleted
                      AND (s.created_at, s.message_id) < (m.created_at, m.message_id)
                ),
                false
            ) AS "welcomes!"
        FROM messages m
        JOIN threads t ON t.thread_id = m.thread_id
        JOIN messages r ON r.message_id = t.message_id
        LEFT JOIN messages p ON p.message_id = m.parent_id
        WHERE m.message_id = $1
        "#,
        message_id,
        QUICK_DRAW_MINUTES,
        ARCHAEOLOGIST_DORMANT_DAYS
    )
    .fetch_optional(&mut *db)
    .await?;

    let Some(answer) = answer else {
        return Ok(None);
    };

    let Some(user_id) = answer.user_id else {
        return Ok(None);
    };

    if !answer.answer {
        return Ok(None);
    }

    lock_users(&[user_id], db).await?;

    let own = answer.root_user_id == Some(user_id);
    let candidates = [
        ("archaeologist", !own && answer.revived && (answer.accepted || answer.score >= ARCHAEOLOGIST_SCORE)),
        ("quick_draw", !own && answer.quick && answer.accepted),
        ("welcome_committee", answer.welcomes && answer.score >= WELCOME_SCORE),
        ("self_starter", own && (answer.accepted || answer.score >= SELF_STARTER_SCORE)),
    ];

    let mut granted = false;

    for (slug, deserved) in candidates {
        if deserved && grant_once(slug, user_id, config, db).await? {
            granted = true;
        }
    }

    Ok(granted.then_some(user_id))
}
