use cf_core::CoreError;
use sqlx::PgConnection;

mod cleanup_job;

pub use cleanup_job::AuditingCleanupJob;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Create,
    Update,
    Destroy,
    Autodestroy,
    Merge,
    Retag,
    Confirm,
    Archive,
    ArchiveDelete,
    Restore,
    FlagNoAnswer,
    UnflagNoAnswer,
    Sticky,
    Unsticky,
    NoArchive,
    DoArchive,
    Move,
    Split,
    AcceptedScore,
    AcceptedNoUnscore,
    BadgeGained,
}

impl Act {
    pub fn as_str(&self) -> &'static str {
        match self {
            Act::Create => "create",
            Act::Update => "update",
            Act::Destroy => "destroy",
            Act::Autodestroy => "autodestroy",
            Act::Merge => "merge",
            Act::Retag => "retag",
            Act::Confirm => "confirm",
            Act::Archive => "archive",
            Act::ArchiveDelete => "archive-del",
            Act::Restore => "restore",
            Act::FlagNoAnswer => "flag-no-answer",
            Act::UnflagNoAnswer => "unflag-no-answer",
            Act::Sticky => "sticky",
            Act::Unsticky => "unsticky",
            Act::NoArchive => "no-archive-yes",
            Act::DoArchive => "no-archive-no",
            Act::Move => "move",
            Act::Split => "split",
            Act::AcceptedScore => "accepted-score",
            Act::AcceptedNoUnscore => "accepted-no-unscore",
            Act::BadgeGained => "badge-gained",
        }
    }
}

pub trait Auditable {
    const RELATION: &'static str;

    fn audit_id(&self) -> i64;
    fn serialize(&self, db: &mut PgConnection) -> impl Future<Output = Result<serde_json::Value, CoreError>> + Send;
}

pub async fn audit<T: Auditable>(
    obj: &T,
    act: Act,
    user_id: Option<i64>,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    let contents = obj.serialize(&mut *db).await?;

    sqlx::query!(
        r#"
        INSERT INTO auditing (relation, relid, act, contents, user_id, created_at)
        VALUES ($1, $2, $3, $4, $5, NOW() AT TIME ZONE 'utc')
        "#,
        T::RELATION,
        obj.audit_id(),
        act.as_str(),
        contents,
        user_id
    )
    .execute(&mut *db)
    .await?;

    Ok(())
}

pub fn to_json(value: &impl serde::Serialize) -> Result<serde_json::Value, CoreError> {
    serde_json::to_value(value).map_err(|e| CoreError::General(e.to_string()))
}
