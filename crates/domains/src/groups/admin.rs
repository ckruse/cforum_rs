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
use jiff_sqlx::DateTime;
use sqlx::{Connection, PgConnection, PgExecutor};

use super::{AccessLevel, Group, Permission};
use crate::accounts::HasAvatar;
use crate::auditing::{self, Act};
use crate::effects::Effects;
use crate::live::Affected;
use crate::page_cache::Site;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AdminListedGroup {
    pub group_id: i64,
    pub name: String,
    pub members: i64,
    pub permissions: i64,
    pub updated_at: DateTime,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GroupMember {
    pub user_id: i64,
    pub username: String,
    pub avatar_file_name: Option<String>,
    pub avatar_updated_at: Option<DateTime>,
}

impl HasAvatar for GroupMember {
    fn user_id(&self) -> i64 {
        self.user_id
    }

    fn avatar_file_name(&self) -> Option<&str> {
        self.avatar_file_name.as_deref()
    }

    fn avatar_updated_at(&self) -> Option<&DateTime> {
        self.avatar_updated_at.as_ref()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionRow {
    pub forum_id: String,
    pub permission: String,
}

#[derive(Debug, Clone, Default)]
pub struct GroupData {
    pub name: String,
    pub user_ids: Vec<i64>,
    pub permissions: Vec<PermissionRow>,
}

impl GroupData {
    pub fn from_group(group: &Group, members: &[GroupMember], permissions: &[Permission]) -> Self {
        Self {
            name: group.name.clone(),
            user_ids: members.iter().map(|member| member.user_id).collect(),
            permissions: permissions
                .iter()
                .map(|permission| PermissionRow {
                    forum_id: permission.forum_id.to_string(),
                    permission: permission.permission.as_str().to_owned(),
                })
                .collect(),
        }
    }
}

pub async fn list_admin_groups(db: impl PgExecutor<'_>) -> Result<Vec<AdminListedGroup>, CoreError> {
    sqlx::query_as!(
        AdminListedGroup,
        r#"
        SELECT
            g.group_id,
            g.name,
            (SELECT COUNT(*) FROM groups_users gu WHERE gu.group_id = g.group_id) AS "members!",
            (SELECT COUNT(*) FROM forums_groups_permissions p WHERE p.group_id = g.group_id) AS "permissions!",
            g.updated_at
        FROM groups g
        ORDER BY LOWER(g.name), g.group_id
        "#
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get_group(group_id: i64, db: impl PgExecutor<'_>) -> Result<Option<Group>, CoreError> {
    sqlx::query_as!(Group, "SELECT * FROM groups WHERE group_id = $1", group_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn list_group_members(group_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<GroupMember>, CoreError> {
    sqlx::query_as!(
        GroupMember,
        r#"
        SELECT u.user_id, u.username, u.avatar_file_name, u.avatar_updated_at
        FROM groups_users gu
        INNER JOIN users u USING (user_id)
        WHERE gu.group_id = $1
        ORDER BY LOWER(u.username), u.user_id
        "#,
        group_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn list_members_by_ids(user_ids: &[i64], db: impl PgExecutor<'_>) -> Result<Vec<GroupMember>, CoreError> {
    sqlx::query_as!(
        GroupMember,
        r#"
        SELECT user_id, username, avatar_file_name, avatar_updated_at
        FROM users
        WHERE user_id = ANY($1)
        ORDER BY LOWER(username), user_id
        "#,
        user_ids
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn list_group_permissions(group_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<Permission>, CoreError> {
    sqlx::query_as!(
        Permission,
        r#"
        SELECT p.forum_group_permission_id, p.group_id, p.forum_id, p.permission AS "permission: AccessLevel"
        FROM forums_groups_permissions p
        INNER JOIN forums f USING (forum_id)
        WHERE p.group_id = $1
        ORDER BY f.position, f.forum_id
        "#,
        group_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn group_counts(group_id: i64, db: impl PgExecutor<'_>) -> Result<(i64, i64), CoreError> {
    let row = sqlx::query!(
        r#"
        SELECT
            (SELECT COUNT(*) FROM groups_users WHERE group_id = $1) AS "members!",
            (SELECT COUNT(*) FROM forums_groups_permissions WHERE group_id = $1) AS "permissions!"
        "#,
        group_id
    )
    .fetch_one(db)
    .await?;

    Ok((row.members, row.permissions))
}

struct ValidGroup<'a> {
    name: &'a str,
    user_ids: Vec<i64>,
    forum_ids: Vec<i64>,
    permissions: Vec<String>,
}

async fn name_taken(name: &str, except: Option<i64>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM groups WHERE name = $1 AND group_id IS DISTINCT FROM $2) AS "taken!""#,
        name,
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn existing_user_ids(user_ids: &[i64], db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!("SELECT user_id FROM users WHERE user_id = ANY($1) ORDER BY user_id", user_ids)
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

async fn existing_forum_ids(db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!("SELECT forum_id FROM forums WHERE NOT in_deletion")
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

async fn validate<'a>(
    data: &'a GroupData,
    existing: Option<&Group>,
    db: &mut PgConnection,
) -> Result<ValidGroup<'a>, CoreError> {
    let mut errors = FieldErrors::new();
    let name = data.name.trim();

    validations::required(&mut errors, "name", Some(name), "Bitte geben Sie einen Namen an!");
    validations::max_length(&mut errors, "name", Some(name), 255, "Der Name darf höchstens 255 Zeichen lang sein!");

    if !name.is_empty() && name_taken(name, existing.map(|group| group.group_id), &mut *db).await? {
        errors.add("name", "Es gibt bereits eine Gruppe mit diesem Namen!");
    }

    let user_ids = existing_user_ids(&data.user_ids, &mut *db).await?;

    let forums = existing_forum_ids(&mut *db).await?;
    let mut pairs = Vec::new();

    for row in &data.permissions {
        let forum_id = row.forum_id.trim();

        if forum_id.is_empty() {
            continue;
        }

        let Some(forum_id) = forum_id.parse::<i64>().ok().filter(|id| forums.contains(id)) else {
            errors.add("permissions", "Bitte wählen Sie ein gültiges Forum aus!");
            continue;
        };

        let Some(permission) = AccessLevel::group_from_str(row.permission.trim()) else {
            errors.add("permissions", "Bitte wählen Sie für jedes Forum ein gültiges Recht aus!");
            continue;
        };

        if pairs.iter().any(|(id, _)| *id == forum_id) {
            errors.add("permissions", "Jedes Forum darf nur einmal vorkommen!");
            continue;
        }

        pairs.push((forum_id, permission));
    }

    errors.into_result()?;

    Ok(ValidGroup {
        name,
        user_ids,
        forum_ids: pairs.iter().map(|(forum_id, _)| *forum_id).collect(),
        permissions: pairs
            .iter()
            .map(|(_, permission)| permission.as_str().to_owned())
            .collect(),
    })
}

fn unique_violation(err: sqlx::Error) -> CoreError {
    let name_conflict = err
        .as_database_error()
        .is_some_and(|db_err| db_err.constraint() == Some("groups_name_key"));

    if !name_conflict {
        return CoreError::from(err);
    }

    let mut errors = FieldErrors::new();
    errors.add("name", "Es gibt bereits eine Gruppe mit diesem Namen!");

    CoreError::Validation(errors)
}

async fn member_ids(group_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!("SELECT user_id FROM groups_users WHERE group_id = $1", group_id)
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

async fn replace_assignments(group_id: i64, valid: &ValidGroup<'_>, db: &mut PgConnection) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM groups_users WHERE group_id = $1", group_id)
        .execute(&mut *db)
        .await?;

    sqlx::query!(
        "INSERT INTO groups_users (group_id, user_id) SELECT $1, UNNEST($2::bigint[])",
        group_id,
        &valid.user_ids
    )
    .execute(&mut *db)
    .await?;

    sqlx::query!("DELETE FROM forums_groups_permissions WHERE group_id = $1", group_id)
        .execute(&mut *db)
        .await?;

    sqlx::query!(
        r#"
        INSERT INTO forums_groups_permissions (group_id, forum_id, permission)
        SELECT $1, forum_id, permission
        FROM UNNEST($2::bigint[], $3::varchar[]) AS t(forum_id, permission)
        "#,
        group_id,
        &valid.forum_ids,
        &valid.permissions
    )
    .execute(&mut *db)
    .await?;

    Ok(())
}

fn access_changed(user_ids: Vec<i64>) -> Effects {
    Effects::new()
        .access_changed(Affected::Users(user_ids))
        .page(Site::Forum, "/help")
}

pub async fn create_group(
    data: &GroupData,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<(Group, Effects), CoreError> {
    let mut tx = db.begin().await?;
    let valid = validate(data, None, &mut tx).await?;

    let group = sqlx::query_as!(
        Group,
        r#"
        INSERT INTO groups (name, created_at, updated_at)
        VALUES ($1, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING *
        "#,
        valid.name
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    replace_assignments(group.group_id, &valid, &mut tx).await?;
    auditing::audit(&group, Act::Create, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok((group, access_changed(valid.user_ids)))
}

pub async fn update_group(
    group_id: i64,
    data: &GroupData,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<(Group, Effects)>, CoreError> {
    let mut tx = db.begin().await?;

    let existing = sqlx::query_as!(Group, "SELECT * FROM groups WHERE group_id = $1 FOR UPDATE", group_id)
        .fetch_optional(&mut *tx)
        .await?;

    let Some(existing) = existing else {
        return Ok(None);
    };

    let valid = validate(data, Some(&existing), &mut tx).await?;
    let previous = member_ids(group_id, &mut *tx).await?;

    let group = sqlx::query_as!(
        Group,
        r#"
        UPDATE groups
        SET name = $1, updated_at = NOW() AT TIME ZONE 'utc'
        WHERE group_id = $2
        RETURNING *
        "#,
        valid.name,
        group_id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    replace_assignments(group_id, &valid, &mut tx).await?;
    auditing::audit(&group, Act::Update, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    let mut affected = previous;
    affected.extend(valid.user_ids);
    affected.sort_unstable();
    affected.dedup();

    Ok(Some((group, access_changed(affected))))
}

pub async fn delete_group(
    group_id: i64,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<(Group, Effects)>, CoreError> {
    let mut tx = db.begin().await?;

    let group = sqlx::query_as!(Group, "SELECT * FROM groups WHERE group_id = $1 FOR UPDATE", group_id)
        .fetch_optional(&mut *tx)
        .await?;

    let Some(group) = group else {
        return Ok(None);
    };

    let previous = member_ids(group_id, &mut *tx).await?;
    auditing::audit(&group, Act::Destroy, Some(actor_id), &mut tx).await?;

    sqlx::query!("DELETE FROM groups WHERE group_id = $1", group_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(Some((group, access_changed(previous))))
}
