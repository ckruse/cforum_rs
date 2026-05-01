use cf_core::CoreError;
use cf_core::validations::{self, FieldErrors};
use cf_jobs::EnqueueOpts;
use jiff_sqlx::DateTime;
use sqlx::{Connection, PgConnection};

use crate::forums::Forum;
use crate::messages::Message;
use crate::messages::jobs::ModerationMailerJob;

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "varchar", rename_all = "kebab-case")]
pub enum Reason {
    OffTopic,
    NotConstructive,
    Illegal,
    Duplicate,
    Spam,
    Custom,
}

impl Reason {
    pub const ALL: [Self; 6] = [
        Self::OffTopic,
        Self::NotConstructive,
        Self::Illegal,
        Self::Duplicate,
        Self::Spam,
        Self::Custom,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OffTopic => "off-topic",
            Self::NotConstructive => "not-constructive",
            Self::Illegal => "illegal",
            Self::Duplicate => "duplicate",
            Self::Spam => "spam",
            Self::Custom => "custom",
        }
    }

    pub const PUBLIC: [Self; 5] = [
        Self::OffTopic,
        Self::NotConstructive,
        Self::Illegal,
        Self::Duplicate,
        Self::Spam,
    ];

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.as_str() == value)
    }

    pub fn parse_public(value: &str) -> Option<Self> {
        Self::PUBLIC.into_iter().find(|reason| reason.as_str() == value)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OffTopic => "Der Beitrag ist außerhalb des durch dieses Forum abgedeckten Themenbereichs.",
            Self::NotConstructive => {
                "Der Beitrag ist unkonstruktiv oder provokativ und trägt zu einer Verschlechterung der Stimmung bei."
            }
            Self::Illegal => "Beitrag ist rechtlich problematisch.",
            Self::Duplicate => "Der Beitrag ist ein Duplikat eines anderen Beitrags.",
            Self::Spam => "Beitrag ist Spam.",
            Self::Custom => "sonstiger Grund",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "varchar", rename_all = "kebab-case")]
pub enum ResolutionAction {
    None,
    Delete,
    Manual,
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub moderation_queue_entry_id: i64,
    pub message_id: i64,
    pub reason: Reason,
    pub duplicate_url: Option<String>,
    pub custom_reason: Option<String>,
    pub cleared: bool,
    pub reported: i32,

    pub closer_id: Option<i64>,
    pub closer_name: Option<String>,

    pub resolution: Option<String>,
    pub resolution_action: Option<ResolutionAction>,

    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Debug, Default)]
pub struct ReportInput {
    pub reason: String,
    pub duplicate_url: String,
    pub custom_reason: String,
}

impl ReportInput {
    fn reason(&self) -> Option<Reason> {
        Reason::parse(&self.reason)
    }

    fn duplicate_url(&self) -> Option<&str> {
        if self.reason() == Some(Reason::Duplicate) {
            Some(&self.duplicate_url)
        } else {
            None
        }
    }

    fn custom_reason(&self) -> Option<&str> {
        if self.reason() == Some(Reason::Custom) {
            Some(&self.custom_reason)
        } else {
            None
        }
    }
}

pub fn validate(input: &ReportInput) -> FieldErrors {
    let mut errors = FieldErrors::new();

    match input.reason() {
        Some(Reason::Duplicate) => {
            validations::required(
                &mut errors,
                "duplicate_url",
                Some(&input.duplicate_url),
                "Bitte geben Sie die URL des Original-Beitrags an.",
            );

            validations::url_format(
                &mut errors,
                "duplicate_url",
                Some(&input.duplicate_url),
                "Bitte geben Sie eine http(s)-URL an.",
                "Bitte geben Sie eine gültige URL an.",
            );
        }

        Some(Reason::Custom) => validations::required(
            &mut errors,
            "custom_reason",
            Some(&input.custom_reason),
            "Bitte geben Sie einen Grund an.",
        ),

        Some(_) => {}
        None => errors.add("reason", "Bitte wählen Sie einen Grund aus."),
    }

    errors
}

pub async fn report(message: &Message, input: &ReportInput, db: &mut PgConnection) -> Result<Option<Entry>, CoreError> {
    validate(input).into_result()?;

    let reason = input.reason().expect("validated reason");
    let mut tx = db.begin().await?;

    let entry = record_report(message, input, reason, &mut tx).await?;

    if let Some(entry) = &entry {
        let job = ModerationMailerJob {
            entry_id: entry.moderation_queue_entry_id,
        };

        cf_jobs::enqueue(job, EnqueueOpts::default(), &mut tx).await?;
    }

    tx.commit().await?;

    Ok(entry)
}

async fn record_report(
    message: &Message,
    input: &ReportInput,
    reason: Reason,
    db: &mut PgConnection,
) -> Result<Option<Entry>, CoreError> {
    let inserted = sqlx::query_as!(
        Entry,
        r#"
        INSERT INTO moderation_queue (message_id, reported, reason, duplicate_url, custom_reason, created_at, updated_at)
        VALUES ($1, 1, $2, $3, $4, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        ON CONFLICT (message_id) DO NOTHING
        RETURNING *
        "#,
        message.message_id,
        reason as Reason,
        input.duplicate_url(),
        input.custom_reason()
    )
    .fetch_optional(&mut *db)
    .await?;

    if inserted.is_some() {
        return Ok(inserted);
    }

    let existing = sqlx::query_as!(
        Entry,
        r#"
        SELECT *
        FROM moderation_queue
        WHERE message_id = $1
        FOR UPDATE
        "#,
        message.message_id
    )
    .fetch_one(&mut *db)
    .await?;

    let same_reason = existing.reason == reason
        && existing.duplicate_url.as_deref() == input.duplicate_url()
        && existing.custom_reason.as_deref() == input.custom_reason();

    let reopen = existing.cleared && !same_reason;

    let entry = if reopen {
        let entry = sqlx::query_as!(
            Entry,
            r#"
            UPDATE moderation_queue
            SET reported = reported + 1, cleared = false, reason = $2, duplicate_url = $3, custom_reason = $4,
                resolution = NULL, resolution_action = NULL, closer_id = NULL, closer_name = NULL,
                updated_at = NOW() AT TIME ZONE 'utc'
            WHERE moderation_queue_entry_id = $1
            RETURNING *
            "#,
            existing.moderation_queue_entry_id,
            reason as Reason,
            input.duplicate_url(),
            input.custom_reason()
        )
        .fetch_one(&mut *db)
        .await?;

        Some(entry)
    } else {
        sqlx::query!(
            r#"
            UPDATE moderation_queue
            SET reported = reported + 1, updated_at = NOW() AT TIME ZONE 'utc'
            WHERE moderation_queue_entry_id = $1
            "#,
            existing.moderation_queue_entry_id
        )
        .execute(&mut *db)
        .await?;

        None
    };

    Ok(entry)
}

pub async fn moderator_candidates(forum: &Forum, db: &mut PgConnection) -> Result<Vec<i64>, CoreError> {
    let ids = sqlx::query_scalar!(
        r#"
        SELECT u.user_id
        FROM users u
        WHERE u.active
          AND NOT u.in_deletion
          AND (
            u.admin
            OR EXISTS (
              SELECT 1
              FROM groups_users gu
              JOIN forums_groups_permissions p USING (group_id)
              WHERE gu.user_id = u.user_id AND p.forum_id = $1 AND p.permission = 'moderate'
            )
            OR EXISTS (
              SELECT 1
              FROM badges_users bu
              JOIN badges b USING (badge_id)
              WHERE bu.user_id = u.user_id AND bu.active AND b.badge_type = 'moderator_tools'
            )
          )
        ORDER BY u.user_id
        "#,
        forum.forum_id
    )
    .fetch_all(db)
    .await?;

    Ok(ids)
}

pub async fn get_entry(entry_id: i64, db: &mut PgConnection) -> Result<Option<Entry>, CoreError> {
    let entry = sqlx::query_as!(
        Entry,
        r#"
        SELECT *
        FROM moderation_queue
        WHERE moderation_queue_entry_id = $1
        "#,
        entry_id
    )
    .fetch_optional(db)
    .await?;

    Ok(entry)
}

pub fn report_reason(entry: &Entry) -> String {
    match entry.reason {
        Reason::Custom => entry.custom_reason.clone().unwrap_or_default(),
        Reason::Duplicate => {
            format!("{} ({})", entry.reason.label(), entry.duplicate_url.as_deref().unwrap_or_default())
        }
        reason => reason.label().to_owned(),
    }
}
