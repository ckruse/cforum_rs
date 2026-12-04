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
use crate::groups::AccessLevel;

mod admin;
mod delete_forum_job;
mod stats;
mod stats_job;

pub use admin::{
    AdminListedForum, ForumData, RESERVED_SLUGS, create_forum, forum_counts, get_admin_forum, list_admin_forums,
    next_position, reserved_slug, start_forum_deletion, update_forum,
};
pub use delete_forum_job::DeleteForumJob;
pub use stats::{MonthTotals, Period, UserCount, monthly_authors, monthly_totals, oldest_forum_created, period};
pub use stats_job::ForumStatsJob;

#[derive(Debug, Clone, Copy, Eq, PartialEq, sqlx::Type, Serialize)]
#[sqlx(type_name = "varchar", rename_all = "lowercase")]
#[serde(rename_all = "lowercase")]
pub enum ForumType {
    Blog,
    Forum,
}

impl ForumType {
    pub const ALL: [ForumType; 2] = [ForumType::Forum, ForumType::Blog];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Blog => "blog",
            Self::Forum => "forum",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }
}

#[derive(Clone, Debug, sqlx::FromRow, Serialize)]
pub struct Forum {
    pub forum_id: i64,
    pub slug: String,
    pub short_name: String,
    pub name: String,
    pub description: Option<String>,
    pub keywords: Option<String>,
    pub guest_access: AccessLevel,
    pub user_access: AccessLevel,
    pub position: i32,
    pub active: bool,
    pub visible: bool,
    pub r#type: ForumType,
    pub created_at: DateTime,
    pub updated_at: DateTime,
    pub in_deletion: bool,
    pub host: Option<String>,
}

impl Auditable for Forum {
    const RELATION: &'static str = "forums";

    fn audit_id(&self) -> i64 {
        self.forum_id
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        auditing::to_json(self)
    }
}

pub async fn list_forums(db: impl PgExecutor<'_>) -> Result<Vec<Forum>, CoreError> {
    sqlx::query_as!(Forum, "SELECT * FROM forums WHERE NOT in_deletion ORDER BY position, forum_id")
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}
