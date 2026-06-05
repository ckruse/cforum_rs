use cf_core::CoreError;
use jiff_sqlx::DateTime;
use sqlx::PgExecutor;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Group {
    pub group_id: i64,
    pub name: String,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GroupUser {
    pub group_user_id: i64,
    pub group_id: i64,
    pub user_id: i64,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, sqlx::Type, serde::Serialize)]
#[sqlx(type_name = "varchar", rename_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum PermissionType {
    Moderate,
    Write,
    Read,
    Answer,
    Private,
    KnownRead,
    KnownWrite,
}

impl PermissionType {
    pub const STANDARD: [PermissionType; 6] = [
        PermissionType::Private,
        PermissionType::Read,
        PermissionType::Answer,
        PermissionType::Write,
        PermissionType::KnownRead,
        PermissionType::KnownWrite,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Moderate => "moderate",
            Self::Write => "write",
            Self::Read => "read",
            Self::Answer => "answer",
            Self::Private => "private",
            Self::KnownRead => "known-read",
            Self::KnownWrite => "known-write",
        }
    }

    pub fn standard_from_str(value: &str) -> Option<Self> {
        Self::STANDARD
            .into_iter()
            .find(|permission| permission.as_str() == value)
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Permission {
    pub forum_group_permission_id: i64,
    pub group_id: i64,
    pub forum_id: i64,
    pub permission: PermissionType,
}

pub async fn permissions_for_user(user_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<Permission>, CoreError> {
    sqlx::query_as!(
        Permission,
        r#"
        SELECT p.*
        FROM forums_groups_permissions p
        INNER JOIN groups_users gu USING(group_id)
        WHERE
            gu.user_id=$1
        "#,
        user_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}
