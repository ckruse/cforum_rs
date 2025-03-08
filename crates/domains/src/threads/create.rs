use cf_core::CoreError;
use cf_core::validations::{self, FieldErrors};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use jiff_sqlx::ToSqlx;
use serde::Serialize;
use sqlx::types::Json;
use sqlx::{Connection, PgConnection, PgExecutor};

use super::{Flags, Thread, slug};
use crate::settings::Options;
use crate::slug::slugify;
use crate::tags::{self, ResolvedTags};

const MAX_SLUG_ATTEMPTS: u32 = 10;
const SPAM: &str = "Das sieht nach Spam aus.";
const URL_SCHEME: &str = "Die Adresse muss mit http:// oder https:// beginnen.";
const URL_INVALID: &str = "Die Adresse ist ungültig.";

#[derive(Debug, Clone, Default)]
pub struct NewThread {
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

#[derive(Debug, Clone, Copy, Default)]
pub struct CreateOptions {
    pub create_tags: bool,
    pub autosubscribe: bool,
}

#[derive(Serialize)]
struct MessageFlags<'a> {
    mentions: &'a [(String, i64, bool)],
}

pub async fn validate(
    input: &NewThread,
    tags: &ResolvedTags,
    settings: &Options,
    create_tags: bool,
    db: impl PgExecutor<'_> + Copy,
) -> Result<FieldErrors, CoreError> {
    let mut errors = FieldErrors::new();

    validate_author(&mut errors, input, settings);
    validate_subject(&mut errors, input, settings);
    validate_content(&mut errors, input, settings);
    validate_contact(&mut errors, input, settings);
    validate_tags(&mut errors, input, tags, settings, create_tags);

    if create_tags {
        for problem in tags::new_tag_problems(&tags.unknown, db).await? {
            errors.add("tags", problem);
        }
    }

    if author_taken(&input.author, input.user_id, db).await? {
        errors.add("author", "Dieser Name ist bereits vergeben.");
    }

    Ok(errors)
}

fn validate_author(errors: &mut FieldErrors, input: &NewThread, settings: &Options) {
    let author = Some(input.author.as_str());

    validations::required(errors, "author", author, "Bitte gib deinen Namen an.");
    validations::min_length(errors, "author", author, 2, "Der Name muss mindestens 2 Zeichen lang sein.");
    validations::max_length(errors, "author", author, 60, "Der Name darf höchstens 60 Zeichen lang sein.");
    validations::denylist(errors, "author", author, denylist(&settings.nick_black_list), SPAM);
}

fn validate_subject(errors: &mut FieldErrors, input: &NewThread, settings: &Options) {
    let subject = Some(input.subject.as_str());

    validations::required(errors, "subject", subject, "Bitte gib einen Betreff an.");
    validations::min_length(errors, "subject", subject, 4, "Der Betreff muss mindestens 4 Zeichen lang sein.");
    validations::max_length(errors, "subject", subject, 250, "Der Betreff darf höchstens 250 Zeichen lang sein.");
    validations::denylist(errors, "subject", subject, denylist(&settings.subject_black_list), SPAM);
}

fn validate_content(errors: &mut FieldErrors, input: &NewThread, settings: &Options) {
    let content = Some(input.content.as_str());
    let min = settings.min_message_length.unwrap_or_default().max(0) as usize;
    let max = settings.max_message_length.unwrap_or(i64::MAX).max(0) as usize;

    validations::required(errors, "content", content, "Bitte gib einen Beitragstext an.");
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

fn validate_contact(errors: &mut FieldErrors, input: &NewThread, settings: &Options) {
    let email = Some(input.email.as_str());

    validations::min_length(errors, "email", email, 6, "Die E-Mail-Adresse muss mindestens 6 Zeichen lang sein.");
    validations::max_length(errors, "email", email, 60, "Die E-Mail-Adresse darf höchstens 60 Zeichen lang sein.");
    validations::email_format(errors, "email", email, "Bitte gib eine gültige E-Mail-Adresse an.");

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

fn validate_tags(
    errors: &mut FieldErrors,
    input: &NewThread,
    tags: &ResolvedTags,
    settings: &Options,
    create_tags: bool,
) {
    let count = input.tags.len() as i64;

    if let Some(min) = settings.min_tags_per_message
        && count < min
    {
        errors.add("tags", format!("Bitte gib mindestens {min} Tags an."));
    }

    if let Some(max) = settings.max_tags_per_message
        && count > max
    {
        errors.add("tags", format!("Bitte gib höchstens {max} Tags an."));
    }

    if !create_tags && !tags.unknown.is_empty() {
        errors.add("tags", format!("Folgende Tags sind unbekannt: {}", tags.unknown.join(", ")));
    }
}

fn denylist(patterns: &Option<Vec<String>>) -> &[String] {
    patterns.as_deref().unwrap_or_default()
}

async fn author_taken(author: &str, user_id: Option<i64>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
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

pub async fn create_thread(
    forum_id: i64,
    input: &NewThread,
    tags: &ResolvedTags,
    mentions: &[(String, i64, bool)],
    opts: CreateOptions,
    db: &mut PgConnection,
) -> Result<(Thread, i64), CoreError> {
    let mut tx = db.begin().await?;
    let now = Timestamp::now();

    let message_id = sqlx::query_scalar!(r#"SELECT nextval('messages_message_id_seq') AS "id!""#)
        .fetch_one(&mut *tx)
        .await?;

    let thread = insert_thread(forum_id, message_id, &input.subject, now, &mut tx).await?;
    insert_message(&thread, message_id, input, mentions, now, &mut tx).await?;

    let mut tag_ids = tags.tags.iter().map(|tag| tag.tag_id).collect::<Vec<_>>();

    if opts.create_tags {
        for name in &tags.unknown {
            let slug = slugify(name).ok_or_else(|| CoreError::General(format!("tag {name:?} has no slug")))?;
            tag_ids.push(tags::create(name, &slug, &mut *tx).await?.tag_id);
        }
    }

    for tag_id in tag_ids {
        sqlx::query!("INSERT INTO messages_tags (message_id, tag_id) VALUES ($1, $2)", message_id, tag_id)
            .execute(&mut *tx)
            .await?;
    }

    if opts.autosubscribe
        && let Some(user_id) = input.user_id
    {
        sqlx::query!(
            "INSERT INTO subscriptions (user_id, message_id) VALUES ($1::bigint, $2::bigint)",
            user_id,
            message_id
        )
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    Ok((thread, message_id))
}

async fn insert_thread(
    forum_id: i64,
    message_id: i64,
    subject: &str,
    now: Timestamp,
    db: &mut PgConnection,
) -> Result<Thread, CoreError> {
    let created_at = now.to_zoned(TimeZone::UTC).datetime().to_sqlx();

    for attempt in 0..MAX_SLUG_ATTEMPTS {
        let thread: Option<Thread> = sqlx::query_as(
            r#"
            INSERT INTO threads (slug, forum_id, message_id, flags, created_at, updated_at, latest_message)
            VALUES ($1, $2, $3, $4, $5, $5, $5)
            ON CONFLICT (slug) DO NOTHING
            RETURNING *
            "#,
        )
        .bind(slug::thread_slug(now, subject, attempt))
        .bind(forum_id)
        .bind(message_id)
        .bind(Json(Flags::default()))
        .bind(created_at)
        .fetch_optional(&mut *db)
        .await?;

        if let Some(thread) = thread {
            return Ok(thread);
        }
    }

    Err(CoreError::General("could not generate a unique thread slug".to_owned()))
}

async fn insert_message(
    thread: &Thread,
    message_id: i64,
    input: &NewThread,
    mentions: &[(String, i64, bool)],
    now: Timestamp,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    let created_at = now.to_zoned(TimeZone::UTC).datetime().to_sqlx();

    sqlx::query!(
        r#"
        INSERT INTO messages (
          message_id, thread_id, forum_id, user_id, uuid, author, email, homepage,
          subject, content, problematic_site, flags, format, created_at, updated_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, 'markdown', $13, $13)
        "#,
        message_id,
        thread.thread_id,
        thread.forum_id,
        input.user_id,
        input.uuid.as_deref(),
        &input.author,
        optional(&input.email),
        optional(&input.homepage),
        &input.subject,
        &input.content,
        optional(&input.problematic_site),
        Json(MessageFlags { mentions }) as _,
        created_at
    )
    .execute(db)
    .await?;

    Ok(())
}

fn optional(value: &str) -> Option<&str> {
    if value.is_empty() { None } else { Some(value) }
}
