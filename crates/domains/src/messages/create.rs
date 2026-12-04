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
use cf_core::validations::{self, FieldErrors};
use cf_jobs::EnqueueOpts;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use jiff_sqlx::ToSqlx;
use serde::Serialize;
use sqlx::types::Json;
use sqlx::{Connection, PgConnection, PgExecutor};

use super::jobs::{IndexMessageImagesJob, NotifyNewMessageJob};
use super::{Message, MessageRef};
use crate::auditing::{self, Act};
use crate::badges::NewMessageBadgeDistributorJob;
use crate::effects::Effects;
use crate::forums::Forum;
use crate::messages::subscribe;
use crate::search::IndexMessageJob;
use crate::settings::{Autosubscribe, Options};
use crate::slug::slugify;
use crate::tags::{self, ResolvedTags};
use crate::threads::{Thread, lock_open_thread};

const SPAM: &str = "Das sieht nach Spam aus.";
const URL_SCHEME: &str = "Die Adresse muss mit http:// oder https:// beginnen.";
const URL_INVALID: &str = "Die Adresse ist ungültig.";

#[derive(Debug, Clone, Default)]
pub struct NewMessage {
    pub subject: String,
    pub author: String,
    pub email: String,
    pub homepage: String,
    pub problematic_site: String,
    pub content: String,
    pub tags: Vec<String>,
    pub user_id: Option<i64>,
    pub uuid: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct CreateOptions<'a> {
    pub create_tags: bool,
    pub autosubscribe: Autosubscribe,
    pub settings: &'a Options,
}

#[derive(Debug)]
pub struct Answered {
    pub message_id: i64,
    pub effects: Effects,
    pub forum: Forum,
    pub thread: Thread,
}

#[derive(Serialize)]
struct MessageFlags<'a> {
    mentions: &'a [(String, i64, bool)],
}

pub async fn validate(
    input: &NewMessage,
    tags: &ResolvedTags,
    settings: &Options,
    create_tags: bool,
    db: &mut PgConnection,
) -> Result<FieldErrors, CoreError> {
    let mut errors = FieldErrors::new();

    validate_author(&mut errors, input, settings);
    validate_subject(&mut errors, input, settings);
    validate_content(&mut errors, input, settings);
    validate_contact(&mut errors, input, settings);
    validate_tags(&mut errors, &input.tags, tags, settings, create_tags, &mut *db).await?;

    if author_taken(&input.author, input.user_id, &mut *db).await? {
        errors.add("author", "Dieser Name ist bereits vergeben.");
    }

    Ok(errors)
}

pub(crate) fn validate_author(errors: &mut FieldErrors, input: &NewMessage, settings: &Options) {
    let author = Some(input.author.as_str());

    validations::required(errors, "author", author, "Bitte geben Sie Ihren Namen an.");
    validations::min_length(errors, "author", author, 2, "Der Name muss mindestens 2 Zeichen lang sein.");
    validations::max_length(errors, "author", author, 60, "Der Name darf höchstens 60 Zeichen lang sein.");
    validations::denylist(errors, "author", author, denylist(&settings.nick_black_list), SPAM);
}

pub(crate) fn validate_subject(errors: &mut FieldErrors, input: &NewMessage, settings: &Options) {
    let subject = Some(input.subject.as_str());

    validations::required(errors, "subject", subject, "Bitte geben Sie einen Betreff an.");
    validations::min_length(errors, "subject", subject, 4, "Der Betreff muss mindestens 4 Zeichen lang sein.");
    validations::max_length(errors, "subject", subject, 250, "Der Betreff darf höchstens 250 Zeichen lang sein.");
    validations::denylist(errors, "subject", subject, denylist(&settings.subject_black_list), SPAM);
}

pub(crate) fn validate_content(errors: &mut FieldErrors, input: &NewMessage, settings: &Options) {
    let content = Some(input.content.as_str());
    let min = settings.min_message_length.unwrap_or_default().max(0) as usize;
    let max = settings.max_message_length.unwrap_or(i64::MAX).max(0) as usize;

    validations::required(errors, "content", content, "Bitte geben Sie einen Beitragstext an.");
    validations::min_length(
        errors,
        "content",
        content,
        min,
        &format!("Der Beitragstext muss mindestens {min} Zeichen lang sein."),
    );
    validations::max_length(
        errors,
        "content",
        content,
        max,
        &format!("Der Beitragstext darf höchstens {max} Zeichen lang sein."),
    );
    validations::denylist(errors, "content", content, denylist(&settings.content_black_list), SPAM);
}

pub(crate) fn validate_contact(errors: &mut FieldErrors, input: &NewMessage, settings: &Options) {
    let email = Some(input.email.as_str());

    validations::min_length(errors, "email", email, 6, "Die E-Mail-Adresse muss mindestens 6 Zeichen lang sein.");
    validations::max_length(errors, "email", email, 60, "Die E-Mail-Adresse darf höchstens 60 Zeichen lang sein.");
    validations::email_format(errors, "email", email, "Bitte geben Sie eine gültige E-Mail-Adresse an.");

    for (field, value) in [
        ("homepage", input.homepage.as_str()),
        ("problematic_site", input.problematic_site.as_str()),
    ] {
        let value = Some(value);

        validations::min_length(errors, field, value, 2, "Die Adresse muss mindestens 2 Zeichen lang sein.");
        validations::max_length(errors, field, value, 250, "Die Adresse darf höchstens 250 Zeichen lang sein.");
        validations::url_format(errors, field, value, URL_SCHEME, URL_INVALID);
        validations::denylist(errors, field, value, denylist(&settings.url_black_list), SPAM);
    }
}

pub async fn validate_tags(
    errors: &mut FieldErrors,
    names: &[String],
    tags: &ResolvedTags,
    settings: &Options,
    create_tags: bool,
    db: impl PgExecutor<'_>,
) -> Result<(), CoreError> {
    let count = names.len() as i64;

    if let Some(min) = settings.min_tags_per_message
        && count < min
    {
        errors.add("tags", format!("Bitte geben Sie mindestens {min} Tags an."));
    }

    if let Some(max) = settings.max_tags_per_message
        && count > max
    {
        errors.add("tags", format!("Bitte geben Sie höchstens {max} Tags an."));
    }

    if !create_tags && !tags.unknown.is_empty() {
        errors.add("tags", format!("Folgende Tags sind unbekannt: {}", tags.unknown.join(", ")));
    }

    if create_tags {
        for problem in tags::new_tag_problems(&tags.unknown, db).await? {
            errors.add("tags", problem);
        }
    }

    Ok(())
}

fn denylist(patterns: &Option<Vec<String>>) -> &[String] {
    patterns.as_deref().unwrap_or_default()
}

pub(crate) async fn author_taken(
    author: &str,
    user_id: Option<i64>,
    db: impl PgExecutor<'_>,
) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
          SELECT 1 FROM users WHERE LOWER(username) = LOWER($1) AND user_id IS DISTINCT FROM $2
        ) AS "taken!"
        "#,
        author.trim(),
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

#[tracing::instrument(name = "messages.create_answer", skip_all)]
pub async fn create_answer(
    target: MessageRef<'_>,
    input: &NewMessage,
    tags: &ResolvedTags,
    mentions: &[(String, i64, bool)],
    opts: CreateOptions<'_>,
    db: &mut PgConnection,
) -> Result<Answered, CoreError> {
    let (thread, parent) = (target.thread, target.message);
    let mut tx = db.begin().await?;

    lock_open_thread(thread.thread_id, &mut tx).await?;

    validate(input, tags, opts.settings, opts.create_tags, &mut tx)
        .await?
        .into_result()?;

    let located: Message = sqlx::query_as("SELECT * FROM messages WHERE message_id = $1 FOR SHARE")
        .bind(parent.message_id)
        .fetch_one(&mut *tx)
        .await?;

    if !located.is_open() {
        return Err(CoreError::Forbidden);
    }

    let thread = current_thread(thread, located.thread_id, &mut tx).await?;
    let forum = current_forum(target.forum, located.forum_id, &mut tx).await?;
    let message_id = next_message_id(&mut tx).await?;
    let placement = Placement {
        thread_id: located.thread_id,
        forum_id: located.forum_id,
        parent_id: Some(parent.message_id),
    };

    let message = insert_message(placement, message_id, input, mentions, Timestamp::now(), &mut tx).await?;
    insert_tags(message_id, tags, opts.create_tags, input.user_id, &mut tx).await?;

    if let Some(user_id) = input.user_id {
        autosubscribe(user_id, opts.autosubscribe, &thread, parent, message_id, &mut tx).await?;
    }

    auditing::audit(&message, Act::Create, input.user_id, &mut tx).await?;

    cf_jobs::enqueue(NotifyNewMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(IndexMessageImagesJob { message_id }, EnqueueOpts::default(), &mut tx).await?;

    if input.user_id.is_some() {
        cf_jobs::enqueue(NewMessageBadgeDistributorJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    }

    tx.commit().await?;

    let effects = Effects::new().message_created(&forum, &thread, message_id, false);

    Ok(Answered {
        message_id,
        effects,
        forum,
        thread,
    })
}

async fn current_thread(thread: &Thread, thread_id: i64, db: &mut PgConnection) -> Result<Thread, CoreError> {
    if thread.thread_id == thread_id {
        return Ok(thread.clone());
    }

    lock_open_thread(thread_id, &mut *db).await?;

    sqlx::query_as("SELECT * FROM threads WHERE thread_id = $1")
        .bind(thread_id)
        .fetch_one(db)
        .await
        .map_err(CoreError::from)
}

async fn current_forum(forum: &Forum, forum_id: i64, db: &mut PgConnection) -> Result<Forum, CoreError> {
    if forum.forum_id == forum_id {
        return Ok(forum.clone());
    }

    sqlx::query_as("SELECT * FROM forums WHERE forum_id = $1")
        .bind(forum_id)
        .fetch_one(db)
        .await
        .map_err(CoreError::from)
}

pub(crate) async fn next_message_id(db: &mut PgConnection) -> Result<i64, CoreError> {
    sqlx::query_scalar!(r#"SELECT nextval('messages_message_id_seq') AS "id!""#)
        .fetch_one(db)
        .await
        .map_err(CoreError::from)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Placement {
    pub thread_id: i64,
    pub forum_id: i64,
    pub parent_id: Option<i64>,
}

pub(crate) async fn insert_message(
    placement: Placement,
    message_id: i64,
    input: &NewMessage,
    mentions: &[(String, i64, bool)],
    now: Timestamp,
    db: &mut PgConnection,
) -> Result<Message, CoreError> {
    let created_at = now.to_zoned_datetime(TimeZone::UTC).datetime().to_sqlx();

    sqlx::query_as(
        r#"
        INSERT INTO messages (
          message_id, thread_id, forum_id, parent_id, user_id, uuid, author, email, homepage,
          subject, content, problematic_site, flags, format, created_at, updated_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, 'markdown', $14, $14)
        RETURNING *
        "#,
    )
    .bind(message_id)
    .bind(placement.thread_id)
    .bind(placement.forum_id)
    .bind(placement.parent_id)
    .bind(input.user_id)
    .bind(input.uuid.as_deref())
    .bind(&input.author)
    .bind(optional(&input.email))
    .bind(optional(&input.homepage))
    .bind(&input.subject)
    .bind(&input.content)
    .bind(optional(&input.problematic_site))
    .bind(Json(MessageFlags { mentions }))
    .bind(created_at)
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub async fn retag(
    target: MessageRef<'_>,
    names: &[String],
    tags: &ResolvedTags,
    create_tags: bool,
    settings: &Options,
    user_id: Option<i64>,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    let message = target.message;
    let mut tx = db.begin().await?;

    let mut errors = FieldErrors::new();
    validate_tags(&mut errors, names, tags, settings, create_tags, &mut *tx).await?;
    errors.into_result()?;

    replace_tags(message.message_id, tags, create_tags, user_id, &mut tx).await?;
    auditing::audit(message, Act::Retag, user_id, &mut tx).await?;

    let message_id = message.message_id;
    cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    Ok(Effects::new().thread_changed(target.forum, target.thread, &message.tags))
}

pub(crate) async fn replace_tags(
    message_id: i64,
    tags: &ResolvedTags,
    create_tags: bool,
    user_id: Option<i64>,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM messages_tags WHERE message_id = $1", message_id)
        .execute(&mut *db)
        .await?;

    insert_tags(message_id, tags, create_tags, user_id, db).await
}

pub(crate) async fn insert_tags(
    message_id: i64,
    tags: &ResolvedTags,
    create_tags: bool,
    user_id: Option<i64>,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    let mut tag_ids = tags.tags.iter().map(|tag| tag.tag_id).collect::<Vec<_>>();

    if create_tags {
        for name in &tags.unknown {
            let slug = slugify(name).ok_or_else(|| CoreError::General(format!("tag {name:?} has no slug")))?;
            tag_ids.push(tags::create(name, &slug, user_id, &mut *db).await?.tag_id);
        }
    }

    for tag_id in tag_ids {
        sqlx::query!("INSERT INTO messages_tags (message_id, tag_id) VALUES ($1, $2)", message_id, tag_id)
            .execute(&mut *db)
            .await?;
    }

    Ok(())
}

async fn autosubscribe(
    user_id: i64,
    mode: Autosubscribe,
    thread: &Thread,
    parent: &Message,
    message_id: i64,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    let target = match mode {
        Autosubscribe::No => return Ok(()),
        Autosubscribe::Yes => parent.message_id,
        Autosubscribe::Own => message_id,
        Autosubscribe::Root => thread.message_id,
    };

    let ancestors = ancestor_ids(thread, parent);

    let subscribed = sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM subscriptions WHERE user_id = $1 AND message_id = ANY($2)) AS "subscribed!""#,
        user_id,
        &ancestors
    )
    .fetch_one(&mut *db)
    .await?;

    if !subscribed {
        subscribe(user_id, target, &mut *db).await?;
    }

    Ok(())
}

pub fn ancestor_ids(thread: &Thread, message: &Message) -> Vec<i64> {
    let mut ids = vec![message.message_id];
    let mut parent_id = message.parent_id;

    while let Some(id) = parent_id
        && !ids.contains(&id)
    {
        ids.push(id);
        parent_id = thread
            .messages
            .iter()
            .find(|m| m.message_id == id)
            .and_then(|m| m.parent_id);
    }

    ids
}

pub(crate) fn optional(value: &str) -> Option<&str> {
    if value.is_empty() { None } else { Some(value) }
}
