use cf_domains::badges::{Badge, BadgeGroup};
use cf_domains::profiles::MonthCount;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};

use crate::helpers;
use crate::middlewares::context::Ctx;
use crate::views::badges::description_html;
use crate::views::users::{Month, months_between};

pub struct HelpBadgeGroup {
    pub badge_group_id: i32,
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

    let tz = TimeZone::get("Europe/Berlin").unwrap_or(TimeZone::UTC);
    let last = Timestamp::now().to_zoned(tz).date().first_of_month();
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
