use cf_core::CoreError;
use jiff_sqlx::DateTime;
use sqlx::PgExecutor;

#[derive(Debug, Clone, Copy)]
pub struct Overview {
    pub users: i64,
    pub unconfirmed_users: i64,
    pub badges: i64,
    pub images: i64,
    pub forums: i64,
    pub groups: i64,
    pub search_sections: i64,
    pub redirections: i64,
    pub advent_years: i64,
    pub audit_today: i64,
    pub jobs_waiting: i64,
    pub jobs_failed: i64,
}

#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub auditing_id: i64,
    pub relation: String,
    pub relid: i64,
    pub act: String,
    pub user_id: Option<i64>,
    pub username: Option<String>,
    pub author: Option<String>,
    pub edit_author: Option<String>,
    pub contents_username: Option<String>,
    pub subject: Option<String>,
    pub link_message_id: Option<i64>,
    pub link_thread_slug: Option<String>,
    pub link_forum_id: Option<i64>,
    pub link_deleted: Option<bool>,
    pub created_at: DateTime,
}

pub async fn overview(today: DateTime, db: impl PgExecutor<'_>) -> Result<Overview, CoreError> {
    let overview = sqlx::query_as!(
        Overview,
        r#"
        SELECT (SELECT COUNT(*) FROM users) AS "users!",
               (SELECT COUNT(*) FROM users WHERE confirmed_at IS NULL) AS "unconfirmed_users!",
               (SELECT COUNT(*) FROM badges) AS "badges!",
               (SELECT COUNT(*) FROM media) AS "images!",
               (SELECT COUNT(*) FROM forums) AS "forums!",
               (SELECT COUNT(*) FROM groups) AS "groups!",
               (SELECT COUNT(*) FROM search_sections) AS "search_sections!",
               (SELECT COUNT(*) FROM redirections) AS "redirections!",
               (SELECT COUNT(DISTINCT EXTRACT(YEAR FROM date)) FROM advent_calendar_days) AS "advent_years!",
               (SELECT COUNT(*) FROM auditing WHERE created_at >= $1) AS "audit_today!",
               (SELECT COUNT(*) FROM jobs WHERE status IN ('pending', 'running')) AS "jobs_waiting!",
               (SELECT COUNT(*) FROM jobs WHERE status = 'failed') AS "jobs_failed!"
        "#,
        today as DateTime
    )
    .fetch_one(db)
    .await?;

    Ok(overview)
}

pub async fn recent_audit_entries(limit: i64, db: impl PgExecutor<'_>) -> Result<Vec<AuditEntry>, CoreError> {
    let entries = sqlx::query_as!(
        AuditEntry,
        r#"
        SELECT a.auditing_id,
               a.relation,
               a.relid,
               a.act,
               a.user_id::bigint AS user_id,
               u.username AS "username?",
               a.contents->>'author' AS author,
               a.contents->>'edit_author' AS edit_author,
               a.contents->>'username' AS contents_username,
               CASE a.relation
                 WHEN 'messages' THEN a.contents->>'subject'
                 WHEN 'message_versions' THEN a.contents->>'subject'
                 WHEN 'threads' THEN (
                   SELECT m->>'subject'
                   FROM json_array_elements(a.contents->'messages') m
                   WHERE m->>'message_id' = a.contents->>'message_id'
                   LIMIT 1
                 )
                 WHEN 'moderation_queue' THEN msg.subject
               END AS subject,
               l.link_message_id,
               t.slug AS "link_thread_slug?",
               t.forum_id AS "link_forum_id?",
               msg.deleted AS "link_deleted?",
               a.created_at
        FROM auditing a
        CROSS JOIN LATERAL (
          SELECT CASE a.relation
                   WHEN 'messages' THEN a.relid
                   WHEN 'threads' THEN (a.contents->>'message_id')::bigint
                   WHEN 'message_versions' THEN (a.contents->>'message_id')::bigint
                   WHEN 'moderation_queue' THEN (a.contents->>'message_id')::bigint
                 END AS link_message_id
        ) l
        LEFT JOIN users u ON u.user_id = a.user_id
        LEFT JOIN messages msg ON msg.message_id = l.link_message_id
        LEFT JOIN threads t ON t.thread_id = msg.thread_id
        ORDER BY a.created_at DESC, a.auditing_id DESC
        LIMIT $1
        "#,
        limit
    )
    .fetch_all(db)
    .await?;

    Ok(entries)
}
