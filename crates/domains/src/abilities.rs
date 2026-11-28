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

use sqlx::PgConnection;

use crate::accounts::{SessionUser, SessionUserTrait};
use crate::forums::Forum;
use crate::groups::{Permission, PermissionType};

pub fn admin<T: SessionUserTrait>(user: Option<&T>) -> bool {
    user.is_some_and(|u| u.is_admin())
}

pub fn access_forum_anonymous(forum: &Forum) -> bool {
    matches!(forum.standard_permission, PermissionType::Read | PermissionType::Write | PermissionType::Answer)
}

pub fn access_forum_user(forum: &Forum, permissions: &[Permission]) -> bool {
    matches!(forum.standard_permission, PermissionType::KnownRead | PermissionType::KnownWrite)
        || permissions.iter().any(|p| p.forum_id == forum.forum_id)
}

#[derive(Clone, Copy, Debug)]
pub enum Access {
    Read,
    Write,
    Answer,
    Moderate,
}

pub async fn access_forum<T: SessionUserTrait>(
    user: Option<&T>,
    forum: &Forum,
    access: Access,
    db: &mut PgConnection,
) -> bool {
    if admin(user) {
        return true;
    }

    let Some(user) = user else {
        return decide(forum, access, false, false, &[]);
    };

    let Ok(permissions) = user.permissions(db).await else {
        return false;
    };

    let moderator = user.is_global_moderator(db).await.unwrap_or(false);

    decide(forum, access, true, moderator, &granted(forum, &permissions))
}

pub fn session_access_forum(user: Option<&SessionUser>, forum: &Forum, access: Access) -> bool {
    match user {
        Some(user) if user.admin => true,
        Some(user) => decide(forum, access, true, user.global_moderator, &granted(forum, &user.permissions)),
        None => decide(forum, access, false, false, &[]),
    }
}

fn granted(forum: &Forum, permissions: &[Permission]) -> Vec<PermissionType> {
    permissions
        .iter()
        .filter(|p| p.forum_id == forum.forum_id)
        .map(|p| p.permission)
        .collect()
}

fn decide(forum: &Forum, access: Access, signed_in: bool, user_is_moderator: bool, granted: &[PermissionType]) -> bool {
    let public =
        matches!(forum.standard_permission, PermissionType::Read | PermissionType::Write | PermissionType::Answer);

    let known =
        signed_in && matches!(forum.standard_permission, PermissionType::KnownRead | PermissionType::KnownWrite);

    let moderator = user_is_moderator && (public || known || !granted.is_empty());

    match access {
        Access::Read => public || known || !granted.is_empty(),

        Access::Answer => {
            matches!(forum.standard_permission, PermissionType::Answer | PermissionType::Write)
                || (signed_in && forum.standard_permission == PermissionType::KnownWrite)
                || moderator
                || granted
                    .iter()
                    .any(|p| matches!(*p, PermissionType::Answer | PermissionType::Write | PermissionType::Moderate))
        }

        Access::Write => {
            forum.standard_permission == PermissionType::Write
                || (signed_in && forum.standard_permission == PermissionType::KnownWrite)
                || moderator
                || granted
                    .iter()
                    .any(|p| matches!(*p, PermissionType::Write | PermissionType::Moderate))
        }

        Access::Moderate => moderator || granted.contains(&PermissionType::Moderate),
    }
}

pub fn visible_forum<T: SessionUserTrait>(user: Option<&T>, forum: &Forum, permissions: &[Permission]) -> bool {
    admin(user) || access_forum_anonymous(forum) || (user.is_some() && access_forum_user(forum, permissions))
}
