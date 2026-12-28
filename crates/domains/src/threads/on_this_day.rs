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

use std::sync::Arc;
use std::time::{Duration, Instant};

use cf_core::{CoreError, time};
use cf_query_builder as sql;
use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};
use moka::Expiry;
use sqlx::PgPool;

use super::{Thread, ThreadQuery, archive};
use crate::forums::{Forum, ForumType};
use crate::groups::AccessLevel;
use crate::visibility::{Deleted, Visibility};

const STEP_YEARS: i16 = 5;
const MIN_ANSWERS: i64 = 3;
const WINDOW_DAYS: i32 = 31;

#[derive(Debug, Clone)]
pub struct Anniversary {
    pub years_ago: i16,
    pub date: Date,
    pub posted_on: Option<Date>,
    pub thread: Thread,
    pub answers: usize,
}

#[derive(Debug, Clone)]
pub struct OnThisDay {
    pub date: Date,
    pub entries: Vec<Anniversary>,
}

impl OnThisDay {
    pub fn contains(&self, thread_id: i64) -> bool {
        self.entries.iter().any(|entry| entry.thread.thread_id == thread_id)
    }
}

pub fn public_forum_ids(forums: &[Arc<Forum>]) -> Vec<i64> {
    forums
        .iter()
        .filter(|f| f.visible && f.active && !f.in_deletion)
        .filter(|f| f.r#type == ForumType::Forum && f.guest_access != AccessLevel::None)
        .map(|f| f.forum_id)
        .collect()
}

pub fn until_midnight(date: Date) -> Duration {
    let Ok(tomorrow) = date.tomorrow() else {
        return Duration::ZERO;
    };

    let Ok(midnight) = tomorrow.to_zoned_datetime(time::forum_tz()) else {
        return Duration::ZERO;
    };

    Duration::try_from(midnight.timestamp().duration_since(Timestamp::now())).unwrap_or_default()
}

pub async fn compute(date: Date, forum_ids: Vec<i64>, db: &PgPool) -> Result<OnThisDay, CoreError> {
    let vis = Visibility {
        forum_ids,
        user_id: None,
        view_all_forum_ids: Vec::new(),
        deleted: Deleted::Hide,
    };

    let mut entries = Vec::new();

    let Some((first, _)) = archive::range(&vis, db).await? else {
        return Ok(OnThisDay { date, entries });
    };

    let mut years_ago = STEP_YEARS;

    while date.year() - years_ago >= first.year() {
        if let Ok(day) = date.checked_sub(years_ago.years())
            && let Some((thread, answers)) = best_thread(&vis, day, db).await?
        {
            let posted_on = time::local(&thread.created_at).date();
            let same_day = (posted_on.month(), posted_on.day()) == (date.month(), date.day());

            entries.push(Anniversary {
                years_ago,
                date: day,
                posted_on: (!same_day).then_some(posted_on),
                thread,
                answers,
            });
        }

        years_ago += STEP_YEARS;
    }

    Ok(OnThisDay { date, entries })
}

async fn best_thread(vis: &Visibility, day: Date, db: &PgPool) -> Result<Option<(Thread, usize)>, CoreError> {
    let (Ok(from), Ok(to)) = (day.checked_sub(WINDOW_DAYS.days()), day.checked_add((WINDOW_DAYS + 1).days())) else {
        return Ok(None);
    };

    let mut query = sql::select()
        .select("t.thread_id, c.answers")
        .select_with_args(
            "abs((t.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'Europe/Berlin')::date - $n) AS distance",
            vec![jiff_sqlx::Date::from(day)],
        )?
        .from("threads t")
        .inner_join("messages root", "root.message_id = t.message_id");

    let answers = vis.message_condition(&mut query, "a")?;

    let query = vis
        .restrict_messages(query, "root")?
        .inner_join(
            sql::assert_sql_safe(format!(
                "LATERAL (SELECT count(*) AS answers, COALESCE(sum(a.upvotes), 0) AS votes FROM messages a WHERE \
                 a.thread_id = t.thread_id AND a.parent_id IS NOT NULL AND {answers}) c"
            )),
            "true",
        )
        .and_where_with_args("t.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?
        .and_where("NOT t.deleted")
        .and_where_with_args("t.created_at >= $n", vec![time::utc_midnight(from)])?
        .and_where_with_args("t.created_at < $n", vec![time::utc_midnight(to)])?
        .order_by_with_args("c.answers >= $n DESC", vec![MIN_ANSWERS])?
        .order_by("distance")
        .order_by("c.votes + 0.5 * c.answers DESC")
        .order_by("t.thread_id");

    let threads: Vec<(i64, i64, i32)> = query.into_query_as().fetch_all(db).await?;

    let Some(&(_, most_relevant, distance)) = threads.first() else {
        return Ok(None);
    };

    let enough_answers = most_relevant >= MIN_ANSWERS;
    let candidates: Vec<_> = threads
        .into_iter()
        .take_while(|&(_, answers, days)| days == distance && (answers >= MIN_ANSWERS) == enough_answers)
        .collect();

    let position = usize::try_from(distance).unwrap_or_default() % candidates.len();
    let (thread_id, answers, _) = candidates[position];

    let thread = ThreadQuery::new()
        .visibility(vis.clone())
        .thread_id(thread_id)
        .with_messages(true)
        .roots_only(true)
        .fetch_optional(db)
        .await?;

    Ok(thread.map(|thread| (thread, usize::try_from(answers).unwrap_or_default())))
}

pub(crate) struct UntilMidnight;

impl Expiry<(), Arc<OnThisDay>> for UntilMidnight {
    fn expire_after_create(&self, _key: &(), value: &Arc<OnThisDay>, _created_at: Instant) -> Option<Duration> {
        Some(until_midnight(value.date))
    }
}
