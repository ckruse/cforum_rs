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
use jiff_sqlx::DateTime;
use serde::Serialize;
use sqlx::{PgConnection, PgExecutor};

use crate::auditing::{self, Auditable};

mod admin;

pub use admin::{
    AdminListedGroup, GroupData, GroupMember, PermissionRow, create_group, delete_group, get_group, group_counts,
    list_admin_groups, list_group_members, list_group_permissions, list_members_by_ids, update_group,
};

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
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

    pub const GROUP: [PermissionType; 4] = [
        PermissionType::Read,
        PermissionType::Answer,
        PermissionType::Write,
        PermissionType::Moderate,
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

    pub fn group_from_str(value: &str) -> Option<Self> {
        Self::GROUP.into_iter().find(|permission| permission.as_str() == value)
    }
}

#[derive(Serialize)]
struct AuditedPermission {
    forum_id: i64,
    permission: PermissionType,
}

#[derive(Serialize)]
struct AuditedGroup<'a> {
    #[serde(flatten)]
    group: &'a Group,
    user_ids: Vec<i64>,
    permissions: Vec<AuditedPermission>,
}

impl Auditable for Group {
    const RELATION: &'static str = "groups";

    fn audit_id(&self) -> i64 {
        self.group_id
    }

    async fn serialize(&self, db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        let user_ids =
            sqlx::query_scalar!("SELECT user_id FROM groups_users WHERE group_id = $1 ORDER BY user_id", self.group_id)
                .fetch_all(&mut *db)
                .await?;

        let permissions = sqlx::query_as!(
            AuditedPermission,
            r#"
            SELECT forum_id, permission AS "permission: PermissionType"
            FROM forums_groups_permissions
            WHERE group_id = $1
            ORDER BY forum_id, permission
            "#,
            self.group_id
        )
        .fetch_all(&mut *db)
        .await?;

        auditing::to_json(&AuditedGroup {
            group: self,
            user_ids,
            permissions,
        })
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
