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
use sqlx::PgConnection;

use crate::accounts::{SessionUser, SessionUserTrait};
use crate::forums::Forum;
use crate::groups::{AccessLevel, Permission};

pub fn admin<T: SessionUserTrait>(user: Option<&T>) -> bool {
    user.is_some_and(|u| u.is_admin())
}

pub async fn access_level<T: SessionUserTrait>(
    user: Option<&T>,
    forum: &Forum,
    db: &mut PgConnection,
) -> Result<AccessLevel, CoreError> {
    let Some(user) = user else {
        return Ok(forum.guest_access);
    };

    if user.is_admin() {
        return Ok(AccessLevel::Moderate);
    }

    let permissions = user.permissions(db).await?;
    let moderator = user.is_global_moderator(db).await?;

    Ok(user_level(forum, moderator, &permissions))
}

pub async fn access_forum<T: SessionUserTrait>(
    user: Option<&T>,
    forum: &Forum,
    required: AccessLevel,
    db: &mut PgConnection,
) -> Result<bool, CoreError> {
    Ok(access_level(user, forum, db).await? >= required)
}

pub fn session_access_level(user: Option<&SessionUser>, forum: &Forum) -> AccessLevel {
    match user {
        Some(user) if user.admin => AccessLevel::Moderate,
        Some(user) => user_level(forum, user.global_moderator, &user.permissions),
        None => forum.guest_access,
    }
}

pub fn session_access_forum(user: Option<&SessionUser>, forum: &Forum, required: AccessLevel) -> bool {
    session_access_level(user, forum) >= required
}

fn user_level(forum: &Forum, global_moderator: bool, permissions: &[Permission]) -> AccessLevel {
    let level = permissions
        .iter()
        .filter(|p| p.forum_id == forum.forum_id)
        .map(|p| p.permission)
        .fold(forum.guest_access.max(forum.user_access), AccessLevel::max);

    if global_moderator && level >= AccessLevel::Write {
        AccessLevel::Moderate
    } else {
        level
    }
}
