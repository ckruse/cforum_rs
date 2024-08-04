use sqlx::PgConnection;

use crate::accounts::SessionUserTrait;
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
        || permissions.iter().any(|p| {
            p.forum_id == forum.forum_id
                && matches!(
                    p.permission,
                    PermissionType::Read
                        | PermissionType::Write
                        | PermissionType::Answer
                        | PermissionType::KnownRead
                        | PermissionType::KnownWrite
                        | PermissionType::Moderate
                )
        })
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

    let granted: Vec<PermissionType> = if let Some(user) = user {
        let Ok(permissions) = user.permissions(db).await else {
            return false;
        };

        permissions
            .iter()
            .filter(|p| p.forum_id == forum.forum_id)
            .map(|p| p.permission)
            .collect()
    } else {
        vec![]
    };

    let public =
        matches!(forum.standard_permission, PermissionType::Read | PermissionType::Write | PermissionType::Answer);

    let known =
        user.is_some() && matches!(forum.standard_permission, PermissionType::KnownRead | PermissionType::KnownWrite);

    let user_is_moderator = if let Some(user) = user {
        user.is_moderator(db).await.unwrap_or(false)
    } else {
        false
    };
    let moderator = user_is_moderator && (public || known || !granted.is_empty());

    match access {
        Access::Read => public || known || !granted.is_empty(),

        Access::Answer => {
            matches!(forum.standard_permission, PermissionType::Answer | PermissionType::Write)
                || (user.is_some() && forum.standard_permission == PermissionType::KnownWrite)
                || moderator
                || granted
                    .iter()
                    .any(|p| matches!(*p, PermissionType::Answer | PermissionType::Write | PermissionType::Moderate))
        }

        Access::Write => {
            forum.standard_permission == PermissionType::Write
                || (user.is_some() && forum.standard_permission == PermissionType::KnownWrite)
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
