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
use cf_query_builder::{self as sql, SelectStatement};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Deleted {
    #[default]
    Hide,
    ShowWithReason,
}

#[derive(Debug, Clone, Default)]
pub struct Visibility {
    pub forum_ids: Vec<i64>,
    pub user_id: Option<i64>,
    pub view_all_forum_ids: Vec<i64>,
    pub deleted: Deleted,
}

impl Visibility {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn view_all(&self) -> bool {
        !self.view_all_forum_ids.is_empty()
    }

    pub fn restrict_messages(&self, mut query: SelectStatement, alias: &str) -> Result<SelectStatement, CoreError> {
        let condition = self.message_condition(&mut query, alias)?;
        Ok(query.and_where(sql::assert_sql_safe(condition)))
    }

    pub fn deleted_condition(&self, query: &mut SelectStatement, alias: &str) -> Result<String, CoreError> {
        if !self.view_all() {
            return Ok(format!("NOT {alias}.deleted"));
        }

        let n = query.add_arg(self.view_all_forum_ids.clone())?;

        Ok(format!("({alias}.forum_id = ANY(${n}) OR NOT {alias}.deleted)"))
    }

    pub fn message_condition(&self, query: &mut SelectStatement, alias: &str) -> Result<String, CoreError> {
        let deleted = match self.deleted {
            Deleted::Hide => format!("NOT {alias}.deleted"),
            Deleted::ShowWithReason => {
                format!("(NOT {alias}.deleted OR NULLIF({alias}.flags->>'reason', '') IS NOT NULL)")
            }
        };

        let draft = match self.user_id {
            Some(user_id) => {
                let n = query.add_arg(user_id)?;
                format!("(NOT {alias}.draft OR {alias}.user_id = ${n})")
            }

            None => format!("NOT {alias}.draft"),
        };

        if !self.view_all() {
            return Ok(format!("{deleted} AND {draft}"));
        }

        let n = query.add_arg(self.view_all_forum_ids.clone())?;

        Ok(format!("({alias}.forum_id = ANY(${n}) OR ({deleted} AND {draft}))"))
    }
}
