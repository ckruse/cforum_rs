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

#[derive(Debug, Clone, Copy, Eq, PartialEq, sqlx::Type)]
#[sqlx(type_name = "varchar", rename_all = "kebab-case")]
pub enum PermissionType {
    Moderate,
    Write,
    Read,
    Answer,
    Private,
    KnownRead,
    KnownWrite,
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
