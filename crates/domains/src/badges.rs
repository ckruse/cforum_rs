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
use cf_core::config::Config;
use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection, PgExecutor};

use crate::accounts::HasAvatar;
use crate::auditing::{self, Act, Auditable};
use crate::effects::Effects;
use crate::live::Affected;
use crate::notifications::{self, ObjectType};
use crate::paths;

mod accept_badge_distributor_job;
mod admin;
mod answer_badges;
mod group_admin;
mod new_message_badge_distributor_job;
mod regular_badge_distributor_job;
mod score_badge_distributor_job;
mod vote_badge_distributor_job;
mod yearling_badge_distributor_job;

pub use accept_badge_distributor_job::AcceptBadgeDistributorJob;
pub use admin::{
    AdminListedBadge, BadgeData, DeletedBadge, badge_holder_count, create_badge, delete_badge, list_admin_badges,
    update_badge,
};
pub use group_admin::{
    AdminListedBadgeGroup, BadgeGroupData, badge_group_badge_count, create_badge_group, delete_badge_group,
    get_badge_group, list_admin_badge_groups, list_group_badge_ids, update_badge_group,
};
pub use new_message_badge_distributor_job::NewMessageBadgeDistributorJob;
pub use regular_badge_distributor_job::RegularBadgeDistributorJob;
pub use score_badge_distributor_job::ScoreBadgeDistributorJob;
pub use vote_badge_distributor_job::VoteBadgeDistributorJob;
pub use yearling_badge_distributor_job::YearlingBadgeDistributorJob;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "badge_medal_type_t", rename_all = "lowercase")]
pub enum BadgeMedalType {
    Bronze,
    Silver,
    Gold,
}

impl BadgeMedalType {
    pub const ALL: [BadgeMedalType; 3] = [Self::Bronze, Self::Silver, Self::Gold];

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|medal| medal.as_str() == value)
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bronze => "bronze",
            Self::Silver => "silver",
            Self::Gold => "gold",
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::Bronze => "Bronze-Medaille",
            Self::Silver => "Silber-Medaille",
            Self::Gold => "Gold-Medaille",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "varchar")]
pub enum BadgeType {
    #[sqlx(rename = "upvote")]
    Upvote,
    #[sqlx(rename = "downvote")]
    Downvote,
    #[sqlx(rename = "retag")]
    Retag,
    #[sqlx(rename = "create_tag")]
    CreateTag,
    #[sqlx(rename = "create_tag_synonym")]
    CreateTagSynonym,
    #[sqlx(rename = "edit_question")]
    EditQuestion,
    #[sqlx(rename = "edit_answer")]
    EditAnswer,
    #[sqlx(rename = "moderator_tools")]
    ModeratorTools,
    #[sqlx(rename = "seo_profi")]
    SeoProfi,
    #[sqlx(rename = "custom")]
    Custom,
}

impl BadgeType {
    pub const ALL: [BadgeType; 10] = [
        Self::Upvote,
        Self::Downvote,
        Self::Retag,
        Self::CreateTag,
        Self::CreateTagSynonym,
        Self::EditQuestion,
        Self::EditAnswer,
        Self::ModeratorTools,
        Self::SeoProfi,
        Self::Custom,
    ];

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|badge_type| badge_type.as_str() == value)
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Upvote => "upvote",
            Self::Downvote => "downvote",
            Self::Retag => "retag",
            Self::CreateTag => "create_tag",
            Self::CreateTagSynonym => "create_tag_synonym",
            Self::EditQuestion => "edit_question",
            Self::EditAnswer => "edit_answer",
            Self::ModeratorTools => "moderator_tools",
            Self::SeoProfi => "seo_profi",
            Self::Custom => "custom",
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::Upvote => "Upvote",
            Self::Downvote => "Downvote",
            Self::Retag => "Recht neu zu taggen",
            Self::CreateTag => "Recht Tags zu erstellen",
            Self::CreateTagSynonym => "Recht Tag-Synonyme zu erstellen",
            Self::EditQuestion => "Recht Fragen zu editieren",
            Self::EditAnswer => "Recht Antworten zu editieren",
            Self::ModeratorTools => "Zugriff auf Moderationstools",
            Self::SeoProfi => "SEO-Profi",
            Self::Custom => "benutzerdefiniert",
        }
    }
}

const SYSTEM_SLUGS: [&str; 39] = [
    "upvote",
    "downvote",
    "retag",
    "seo_profi",
    "create_tag",
    "create_tag_synonym",
    "edit_question",
    "edit_answer",
    "moderator_tools",
    "yearling",
    "autobiographer",
    "chisel",
    "brush",
    "quill",
    "pen",
    "printing_press",
    "typewriter",
    "matrix_printer",
    "inkjet_printer",
    "laser_printer",
    "1000_monkeys",
    "voter",
    "donee",
    "nice_answer",
    "good_answer",
    "great_answer",
    "superb_answer",
    "controverse",
    "enthusiast",
    "critic",
    "teacher",
    "rescuer",
    "night_owl",
    "early_bird",
    "archaeologist",
    "quick_draw",
    "welcome_committee",
    "regular",
    "self_starter",
];

pub fn is_system_slug(slug: &str) -> bool {
    SYSTEM_SLUGS.contains(&slug)
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Badge {
    pub badge_id: i64,
    pub score_needed: Option<i32>,
    pub name: String,
    pub description: Option<String>,
    pub slug: String,
    pub badge_medal_type: BadgeMedalType,
    pub badge_type: BadgeType,
    pub order: i32,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

impl Badge {
    pub fn is_system(&self) -> bool {
        is_system_slug(&self.slug)
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BadgeUser {
    pub badge_user_id: i64,
    pub user_id: i64,
    pub badge_id: i64,
    pub active: bool,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Debug, Clone)]
pub struct ListedBadge {
    pub badge_id: i64,
    pub name: String,
    pub slug: String,
    pub badge_medal_type: BadgeMedalType,
    pub score_needed: Option<i32>,
    pub holders: i64,
}

#[derive(Debug, Clone)]
pub struct Holder {
    pub user_id: i64,
    pub username: String,
    pub avatar_file_name: Option<String>,
    pub avatar_updated_at: Option<DateTime>,
    pub times: i64,
    pub created_at: DateTime,
}

impl HasAvatar for Holder {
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

pub async fn list_badges(db: impl PgExecutor<'_>) -> Result<Vec<ListedBadge>, CoreError> {
    sqlx::query_as!(
        ListedBadge,
        r#"SELECT b.badge_id, b.name, b.slug, b.badge_medal_type, b.score_needed,
                  (SELECT count(DISTINCT bu.user_id)
                     FROM badges_users bu
                    WHERE bu.badge_id = b.badge_id AND bu.active) AS "holders!"
             FROM badges b
            ORDER BY b."order", b.badge_id"#
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get_badge_by_slug(slug: &str, db: impl PgExecutor<'_>) -> Result<Option<Badge>, CoreError> {
    sqlx::query_as!(Badge, "SELECT * FROM badges WHERE slug = $1", slug)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn badge_count(user_id: i64, badge_id: i64, db: impl PgExecutor<'_>) -> Result<i64, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM badges_users WHERE user_id = $1 AND badge_id = $2"#,
        user_id,
        badge_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn lock_users(user_ids: &[i64], db: &mut PgConnection) -> Result<(), CoreError> {
    sqlx::query!("SELECT 1 AS locked FROM users WHERE user_id = ANY($1) ORDER BY user_id FOR UPDATE", user_ids)
        .fetch_all(db)
        .await?;

    Ok(())
}

pub async fn grant_badge(badge: &Badge, user_id: i64, config: &Config, db: &mut PgConnection) -> Result<(), CoreError> {
    let mut tx = db.begin().await?;
    insert_grant(badge, user_id, Some(user_id), config, &mut tx).await?;
    tx.commit().await?;

    Ok(())
}

fn granted_subject(badge: &Badge) -> String {
    format!("Sie haben die {} „{}“ gewonnen!", badge.badge_medal_type.title(), badge.name)
}

async fn insert_grant(
    badge: &Badge,
    user_id: i64,
    actor_id: Option<i64>,
    config: &Config,
    db: &mut PgConnection,
) -> Result<i64, CoreError> {
    let badge_user = sqlx::query_as!(
        BadgeUser,
        r#"
        INSERT INTO badges_users (user_id, badge_id, created_at, updated_at)
        VALUES ($1, $2, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING *
        "#,
        user_id,
        badge.badge_id
    )
    .fetch_one(&mut *db)
    .await?;

    auditing::audit(&badge_user, Act::BadgeGained, actor_id, &mut *db).await?;

    notifications::create(
        user_id,
        &granted_subject(badge),
        &paths::badge_url(config, &badge.slug),
        badge.badge_id,
        ObjectType::Badge,
        config,
        &mut *db,
    )
    .await
}

pub async fn get_badge(badge_id: i64, db: impl PgExecutor<'_>) -> Result<Option<Badge>, CoreError> {
    sqlx::query_as!(Badge, "SELECT * FROM badges WHERE badge_id = $1", badge_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

#[derive(Debug, Clone)]
pub struct UserGrant {
    pub badge_user_id: i64,
    pub badge_id: i64,
    pub name: String,
    pub slug: String,
    pub badge_medal_type: BadgeMedalType,
    pub active: bool,
    pub created_at: DateTime,
}

pub async fn list_user_grants(user_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<UserGrant>, CoreError> {
    sqlx::query_as!(
        UserGrant,
        r#"
        SELECT
            bu.badge_user_id, bu.badge_id, b.name, b.slug,
            b.badge_medal_type AS "badge_medal_type: BadgeMedalType",
            bu.active, bu.created_at
        FROM badges_users bu
        JOIN badges b USING (badge_id)
        WHERE bu.user_id = $1
        ORDER BY bu.created_at, bu.badge_user_id
        "#,
        user_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

fn grant_changed(user_id: i64) -> Effects {
    Effects::new().access_changed(Affected::Users(vec![user_id]))
}

pub async fn admin_grant_badge(
    badge: &Badge,
    user_id: i64,
    actor_id: i64,
    config: &Config,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    let mut tx = db.begin().await?;
    let notification_id = insert_grant(badge, user_id, Some(actor_id), config, &mut tx).await?;
    tx.commit().await?;

    Ok(grant_changed(user_id).notification(
        user_id,
        granted_subject(badge),
        paths::notification_url(config, notification_id),
    ))
}

pub async fn set_grant_active(
    badge_user_id: i64,
    user_id: i64,
    active: bool,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<(BadgeUser, Effects)>, CoreError> {
    let mut tx = db.begin().await?;

    let badge_user = sqlx::query_as!(
        BadgeUser,
        r#"
        UPDATE badges_users
        SET active = $1, updated_at = NOW() AT TIME ZONE 'utc'
        WHERE badge_user_id = $2 AND user_id = $3
        RETURNING *
        "#,
        active,
        badge_user_id,
        user_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(badge_user) = badge_user else {
        return Ok(None);
    };

    let act = if active {
        Act::BadgeActivated
    } else {
        Act::BadgeDeactivated
    };

    auditing::audit(&badge_user, act, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Some((badge_user, grant_changed(user_id))))
}

pub async fn revoke_grant(
    badge_user_id: i64,
    user_id: i64,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<(BadgeUser, Effects)>, CoreError> {
    let mut tx = db.begin().await?;

    let badge_user = sqlx::query_as!(
        BadgeUser,
        "SELECT * FROM badges_users WHERE badge_user_id = $1 AND user_id = $2 FOR UPDATE",
        badge_user_id,
        user_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(badge_user) = badge_user else {
        return Ok(None);
    };

    auditing::audit(&badge_user, Act::BadgeRemoved, Some(actor_id), &mut tx).await?;

    sqlx::query!("DELETE FROM badges_users WHERE badge_user_id = $1", badge_user_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(Some((badge_user, grant_changed(user_id))))
}

async fn grant_once(slug: &str, user_id: i64, config: &Config, db: &mut PgConnection) -> Result<bool, CoreError> {
    let Some(badge) = get_badge_by_slug(slug, &mut *db).await? else {
        return Ok(false);
    };

    if badge_count(user_id, badge.badge_id, &mut *db).await? > 0 {
        return Ok(false);
    }

    grant_badge(&badge, user_id, config, db).await?;

    Ok(true)
}

pub async fn list_holders(badge_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<Holder>, CoreError> {
    sqlx::query_as!(
        Holder,
        r#"
        SELECT u.user_id, u.username, u.avatar_file_name, u.avatar_updated_at, count(*) AS "times!", min(bu.created_at) AS "created_at!"
        FROM badges_users bu
        JOIN users u USING (user_id)
        WHERE bu.badge_id = $1 AND bu.active
        GROUP BY u.user_id
        ORDER BY lower(u.username), u.user_id
        "#,
        badge_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

#[derive(Debug, Clone)]
pub struct BadgeGroup {
    pub badge_group_id: i64,
    pub name: String,
    pub badges: Vec<Badge>,
}

pub async fn list_badge_groups(db: impl PgExecutor<'_>) -> Result<Vec<BadgeGroup>, CoreError> {
    let rows = sqlx::query!(
        r#"
        SELECT
            bg.badge_group_id, bg.name AS group_name,
            b.badge_id, b.score_needed, b.name, b.description, b.slug,
            b.badge_medal_type AS "badge_medal_type: BadgeMedalType",
            b.badge_type AS "badge_type: BadgeType",
            b."order", b.created_at, b.updated_at
        FROM badge_groups bg
        JOIN badges_badge_groups bbg USING (badge_group_id)
        JOIN badges b USING (badge_id)
        ORDER BY bg.name, bg.badge_group_id, b."order", b.badge_id
        "#
    )
    .fetch_all(db)
    .await?;

    let mut groups: Vec<BadgeGroup> = Vec::new();

    for row in rows {
        let badge = Badge {
            badge_id: row.badge_id,
            score_needed: row.score_needed,
            name: row.name,
            description: row.description,
            slug: row.slug,
            badge_medal_type: row.badge_medal_type,
            badge_type: row.badge_type,
            order: row.order,
            created_at: row.created_at,
            updated_at: row.updated_at,
        };

        match groups.last_mut() {
            Some(group) if group.badge_group_id == row.badge_group_id => group.badges.push(badge),
            _ => groups.push(BadgeGroup {
                badge_group_id: row.badge_group_id,
                name: row.group_name,
                badges: vec![badge],
            }),
        }
    }

    Ok(groups)
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BadgeGroupRecord {
    pub badge_group_id: i64,
    pub name: String,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Serialize)]
struct AuditedBadgeGroup<'a> {
    #[serde(flatten)]
    group: &'a BadgeGroupRecord,
    badge_ids: Vec<i64>,
}

impl Auditable for BadgeGroupRecord {
    const RELATION: &'static str = "badge_groups";

    fn audit_id(&self) -> i64 {
        self.badge_group_id
    }

    async fn serialize(&self, db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        let badge_ids = list_group_badge_ids(self.badge_group_id, &mut *db).await?;

        auditing::to_json(&AuditedBadgeGroup { group: self, badge_ids })
    }
}

impl Auditable for Badge {
    const RELATION: &'static str = "badges";

    fn audit_id(&self) -> i64 {
        self.badge_id
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        auditing::to_json(self)
    }
}

impl Auditable for BadgeUser {
    const RELATION: &'static str = "badges_users";

    fn audit_id(&self) -> i64 {
        self.badge_user_id
    }

    async fn serialize(&self, db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        let badge = sqlx::query_as!(Badge, "SELECT * FROM badges WHERE badge_id = $1", self.badge_id)
            .fetch_one(&mut *db)
            .await?;

        let mut contents = auditing::to_json(&badge)?;

        if let Some(map) = contents.as_object_mut() {
            map.insert("user_id".to_owned(), serde_json::json!(self.user_id));
        }

        Ok(contents)
    }
}
