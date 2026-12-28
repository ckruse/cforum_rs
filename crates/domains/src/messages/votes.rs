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
use cf_jobs::EnqueueOpts;
use sqlx::{Connection, PgConnection, PgExecutor};

use super::{Message, MessageRef};
use crate::auditing::{self, Act};
use crate::badges::{AcceptBadgeDistributorJob, ScoreBadgeDistributorJob, VoteBadgeDistributorJob};
use crate::effects::Effects;
use crate::search::IndexMessageJob;
use crate::settings::Options;

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "varchar")]
pub enum VoteType {
    #[sqlx(rename = "upvote")]
    Up,
    #[sqlx(rename = "downvote")]
    Down,
}

struct OwnVote {
    vote_id: i64,
    vtype: VoteType,
}

fn scored(target: MessageRef<'_>, scored: &Message, actor_id: i64) -> Effects {
    let effects = Effects::new()
        .message_scored(target.forum, target.thread, scored.message_id, scored.upvotes.into(), scored.downvotes.into())
        .user_changed(actor_id)
        .counts_changed(actor_id);

    match scored.user_id {
        Some(author_id) => effects.user_changed(author_id).counts_changed(author_id),
        None => effects,
    }
}

pub async fn vote(
    target: MessageRef<'_>,
    user_id: i64,
    vote_type: VoteType,
    settings: &Options,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    let message = target.message;
    let mut tx = db.begin().await?;

    let previous = locked_own_vote(message.message_id, user_id, &mut tx).await?;

    if previous.as_ref().is_none_or(|previous| previous.vtype != vote_type) {
        if let Some(previous) = previous {
            remove(message.message_id, previous, &mut tx).await?;
        }

        cast(message, user_id, vote_type, settings, &mut tx).await?;
        reindex(message.message_id, &mut tx).await?;
    }

    let voted = reload(message.message_id, &mut tx).await?;
    tx.commit().await?;

    Ok(scored(target, &voted, user_id))
}

pub async fn withdraw(
    target: MessageRef<'_>,
    user_id: i64,
    vote_type: VoteType,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    let message = target.message;
    let mut tx = db.begin().await?;

    let previous = locked_own_vote(message.message_id, user_id, &mut tx).await?;

    if let Some(previous) = previous.filter(|previous| previous.vtype == vote_type) {
        remove(message.message_id, previous, &mut tx).await?;
        reindex(message.message_id, &mut tx).await?;
    }

    let voted = reload(message.message_id, &mut tx).await?;
    tx.commit().await?;

    Ok(scored(target, &voted, user_id))
}

async fn locked_own_vote(message_id: i64, user_id: i64, db: &mut PgConnection) -> Result<Option<OwnVote>, CoreError> {
    sqlx::query!("SELECT 1 AS locked FROM messages WHERE message_id = $1 FOR UPDATE", message_id)
        .fetch_one(&mut *db)
        .await?;

    let own_vote = sqlx::query_as!(
        OwnVote,
        r#"SELECT vote_id, vtype AS "vtype: VoteType" FROM votes WHERE user_id = $1 AND message_id = $2"#,
        user_id,
        message_id
    )
    .fetch_optional(db)
    .await?;

    Ok(own_vote)
}

async fn remove(message_id: i64, vote: OwnVote, db: &mut PgConnection) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM scores WHERE vote_id = $1", vote.vote_id)
        .execute(&mut *db)
        .await?;

    sqlx::query!("DELETE FROM votes WHERE vote_id = $1", vote.vote_id)
        .execute(&mut *db)
        .await?;

    update_counter(message_id, vote.vtype, -1, db).await
}

async fn reindex(message_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
    cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), db).await?;

    Ok(())
}

async fn reload(message_id: i64, db: &mut PgConnection) -> Result<Message, CoreError> {
    let message = sqlx::query_as("SELECT * FROM messages WHERE message_id = $1")
        .bind(message_id)
        .fetch_one(db)
        .await?;

    Ok(message)
}

async fn cast(
    message: &Message,
    user_id: i64,
    vote_type: VoteType,
    settings: &Options,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    let vote_id = sqlx::query_scalar!(
        "INSERT INTO votes (user_id, message_id, vtype, created_at) VALUES ($1, $2, $3, NOW() AT TIME ZONE 'utc') \
         RETURNING vote_id",
        user_id,
        message.message_id,
        vote_type as VoteType
    )
    .fetch_one(&mut *db)
    .await?;

    update_counter(message.message_id, vote_type, 1, &mut *db).await?;

    cf_jobs::enqueue(VoteBadgeDistributorJob { vote_id }, EnqueueOpts::default(), &mut *db).await?;

    let value = match vote_type {
        VoteType::Up => settings.vote_up_value,
        VoteType::Down => settings.vote_down_value,
    }
    .unwrap_or_default();

    if vote_type == VoteType::Down {
        add_vote_score(user_id, vote_id, value, &mut *db).await?;
    }

    if let Some(author_id) = message.user_id {
        add_vote_score(author_id, vote_id, value, &mut *db).await?;
    }

    Ok(())
}

async fn update_counter(message_id: i64, vote_type: VoteType, by: i32, db: &mut PgConnection) -> Result<(), CoreError> {
    match vote_type {
        VoteType::Up => {
            sqlx::query!("UPDATE messages SET upvotes = upvotes + $2 WHERE message_id = $1", message_id, by)
                .execute(db)
                .await?;
        }
        VoteType::Down => {
            sqlx::query!("UPDATE messages SET downvotes = downvotes + $2 WHERE message_id = $1", message_id, by)
                .execute(db)
                .await?;
        }
    }

    Ok(())
}

async fn add_vote_score(user_id: i64, vote_id: i64, value: i32, db: &mut PgConnection) -> Result<(), CoreError> {
    sqlx::query!(
        "INSERT INTO scores (user_id, vote_id, value, created_at) VALUES ($1, $2, $3, NOW() AT TIME ZONE 'utc')",
        user_id,
        vote_id,
        value
    )
    .execute(db)
    .await?;

    Ok(())
}

pub struct VoteState {
    pub upvotes: i32,
    pub downvotes: i32,
    pub own_vote: Option<VoteType>,
    pub accepted: bool,
    pub user_score: i32,
}

pub async fn vote_state(message_id: i64, user_id: i64, db: impl PgExecutor<'_>) -> Result<VoteState, CoreError> {
    sqlx::query_as!(
        VoteState,
        r#"
        SELECT
            m.upvotes,
            m.downvotes,
            (SELECT v.vtype FROM votes v WHERE v.message_id = m.message_id AND v.user_id = $2) AS "own_vote: VoteType",
            COALESCE(m.flags->>'accepted' = 'yes', false) AS "accepted!",
            (SELECT u.score FROM users u WHERE u.user_id = $2) AS "user_score!"
        FROM messages m
        WHERE m.message_id = $1
        "#,
        message_id,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub async fn accept(
    target: MessageRef<'_>,
    user_id: i64,
    settings: &Options,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    let (thread, message) = (target.thread, target.message);
    let mut tx = db.begin().await?;

    let accepted: Option<Message> = sqlx::query_as(
        r#"
        UPDATE messages SET flags = flags || '{"accepted": "yes"}'
        WHERE message_id = $1 AND flags->>'accepted' IS DISTINCT FROM 'yes'
        RETURNING *
        "#,
    )
    .bind(message.message_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(accepted) = accepted else {
        return Ok(Effects::new());
    };

    if let Some(author_id) = accepted.user_id {
        let own_answer = thread.root().is_some_and(|root| root.user_id == Some(author_id));
        let value = if own_answer {
            settings.accept_self_value
        } else {
            settings.accept_value
        }
        .unwrap_or_default();

        sqlx::query!(
            r#"
            INSERT INTO scores (user_id, message_id, value, created_at)
            VALUES ($1, $2, $3, NOW() AT TIME ZONE 'utc')
            ON CONFLICT (user_id, message_id) WHERE message_id IS NOT NULL DO NOTHING
            "#,
            author_id,
            accepted.message_id,
            value
        )
        .execute(&mut *tx)
        .await?;

        if value > 0 {
            cf_jobs::enqueue(ScoreBadgeDistributorJob { user_id: author_id }, EnqueueOpts::default(), &mut tx).await?;
        }
    }

    auditing::audit(&accepted, Act::AcceptedScore, Some(user_id), &mut tx).await?;

    cf_jobs::enqueue(
        AcceptBadgeDistributorJob {
            message_id: accepted.message_id,
        },
        EnqueueOpts::default(),
        &mut tx,
    )
    .await?;

    cf_jobs::enqueue(
        IndexMessageJob {
            message_id: accepted.message_id,
        },
        EnqueueOpts::default(),
        &mut tx,
    )
    .await?;

    tx.commit().await?;

    Ok(scored(target, &accepted, user_id).thread_changed(target.forum, target.thread, &[]))
}

pub async fn unaccept(target: MessageRef<'_>, user_id: i64, db: &mut PgConnection) -> Result<Effects, CoreError> {
    let message = target.message;
    let mut tx = db.begin().await?;

    let unaccepted: Option<Message> = sqlx::query_as(
        "UPDATE messages SET flags = flags - 'accepted' WHERE message_id = $1 AND flags->>'accepted' = 'yes' \
         RETURNING *",
    )
    .bind(message.message_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(unaccepted) = unaccepted else {
        return Ok(Effects::new());
    };

    sqlx::query!("DELETE FROM scores WHERE message_id = $1 AND vote_id IS NULL", unaccepted.message_id)
        .execute(&mut *tx)
        .await?;

    auditing::audit(&unaccepted, Act::AcceptedNoUnscore, Some(user_id), &mut tx).await?;

    cf_jobs::enqueue(
        IndexMessageJob {
            message_id: unaccepted.message_id,
        },
        EnqueueOpts::default(),
        &mut tx,
    )
    .await?;

    tx.commit().await?;

    Ok(scored(target, &unaccepted, user_id).thread_changed(target.forum, target.thread, &[]))
}
