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

use cf_core::time;
use cf_domains::badges::{Badge, BadgeGroup};
use cf_domains::profiles::MonthCount;
use jiff::ToSpan;

use crate::helpers;
use crate::middlewares::context::Ctx;
use crate::views::badges::description_html;
use crate::views::users::{Month, months_between};

pub struct HelpBadgeGroup {
    pub badge_group_id: i64,
    pub name: String,
    pub badges: Vec<HelpBadge>,
}

pub struct HelpBadge {
    pub badge: Badge,
    pub description: Option<String>,
}

pub fn badge_groups(ctx: &Ctx, groups: Vec<BadgeGroup>) -> Vec<HelpBadgeGroup> {
    groups
        .into_iter()
        .map(|group| HelpBadgeGroup {
            badge_group_id: group.badge_group_id,
            name: group.name,
            badges: group
                .badges
                .into_iter()
                .map(|badge| HelpBadge {
                    description: description_html(ctx, &badge),
                    badge,
                })
                .collect(),
        })
        .collect()
}

pub fn last_months(counts: &[MonthCount], months: i32) -> Vec<Month> {
    if counts.is_empty() {
        return Vec::new();
    }

    let last = time::today().first_of_month();
    let first = last.saturating_sub((months - 1).months());

    months_between(
        counts,
        (i32::from(first.year()), i32::from(first.month())),
        (i32::from(last.year()), i32::from(last.month())),
    )
}

pub fn chart_description(months: &[Month]) -> String {
    let (Some(first), Some(last)) = (months.first(), months.last()) else {
        return String::new();
    };

    let max = months.iter().map(|m| m.value).max().unwrap_or(0);

    format!(
        "Neue Zitate pro Monat von {} bis {}, höchstens {} in einem Monat",
        first.name,
        last.name,
        helpers::number(&max)
    )
}
