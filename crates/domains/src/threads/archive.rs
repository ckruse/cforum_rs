use cf_core::CoreError;
use cf_query_builder as sql;
use jiff::ToSpan;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff_sqlx::DateTime;
use sqlx::PgPool;

use crate::visibility::Visibility;

#[cfg(test)]
mod tests;

const TIME_ZONE: &str = "Europe/Berlin";

pub async fn range(vis: &Visibility, db: &PgPool) -> Result<Option<(Date, Date)>, CoreError> {
    let mut query = sql::select()
        .select("min(t.created_at), max(t.created_at)")
        .from("threads t")
        .and_where_with_args("t.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

    if !vis.view_all {
        query = query.and_where("NOT t.deleted");
    }

    let (first, last): (Option<DateTime>, Option<DateTime>) = query.into_query_as().fetch_one(db).await?;

    let (Some(first), Some(last)) = (first, last) else {
        return Ok(None);
    };

    Ok(local_month(first).zip(local_month(last)))
}

pub async fn months(vis: &Visibility, candidates: &[Date], db: &PgPool) -> Result<Vec<Date>, CoreError> {
    let mut dates = Vec::with_capacity(candidates.len());
    let mut froms = Vec::with_capacity(candidates.len());
    let mut tos = Vec::with_capacity(candidates.len());

    for month in candidates {
        let Some((from, to)) = month_bounds(month.year(), month.month().unsigned_abs()) else {
            continue;
        };

        dates.push(jiff_sqlx::Date::from(*month));
        froms.push(from);
        tos.push(to);
    }

    let deleted = if vis.view_all { "" } else { " AND NOT t.deleted" };

    let mut query = sql::select()
        .select("m.month")
        .from("unnest($1::date[], $2::timestamp[], $3::timestamp[]) AS m(month, from_at, to_at)");

    query.add_arg(dates)?;
    query.add_arg(froms)?;
    query.add_arg(tos)?;

    let months: Vec<jiff_sqlx::Date> = query
        .and_where_with_args(
            sql::assert_sql_safe(format!(
                "EXISTS (SELECT 1 FROM threads t WHERE t.forum_id = ANY($n) AND t.created_at >= m.from_at AND \
                 t.created_at < m.to_at{deleted})"
            )),
            vec![vis.forum_ids.clone()],
        )?
        .order_by("m.month DESC")
        .into_query_scalar()
        .fetch_all(db)
        .await?;

    Ok(months.into_iter().map(jiff_sqlx::Date::to_jiff).collect())
}

pub fn months_between(first: Date, last: Date) -> Vec<Date> {
    let mut months = Vec::new();
    let mut month = first.first_of_month();

    while month <= last {
        months.push(month);

        match month.checked_add(1.month()) {
            Ok(next) => month = next,
            Err(_) => break,
        }
    }

    months
}

pub fn month_bounds(year: i16, month: u8) -> Option<(DateTime, DateTime)> {
    let start = Date::new(year, i8::try_from(month).ok()?, 1).ok()?;
    let end = start.checked_add(1.month()).ok()?;

    Some((utc_midnight(start)?, utc_midnight(end)?))
}

fn local_month(value: DateTime) -> Option<Date> {
    let tz = TimeZone::get(TIME_ZONE).ok()?;
    let zoned = value.to_jiff().to_zoned(TimeZone::UTC).ok()?.with_time_zone(tz);

    Some(zoned.date().first_of_month())
}

fn utc_midnight(date: Date) -> Option<DateTime> {
    let tz = TimeZone::get(TIME_ZONE).ok()?;
    let zoned = date.to_zoned(tz).ok()?;

    Some(zoned.with_time_zone(TimeZone::UTC).datetime().into())
}
