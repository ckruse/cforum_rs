use std::sync::Arc;

use cf_core::validations::FieldErrors;
use cf_domains::AppState;
use cf_domains::search::finder::Filter;
use cf_domains::search::query;
use cf_domains::search::sections::{self, SearchSection};
use jiff::Zoned;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff_sqlx::DateTime;

use crate::middlewares::context::Ctx;

const DATE_FORMAT: &str = "%Y-%m-%d";

fn berlin() -> TimeZone {
    TimeZone::get("Europe/Berlin").unwrap_or(TimeZone::UTC)
}

pub fn today() -> Date {
    Zoned::now().with_time_zone(berlin()).date()
}

pub fn parse_date(value: &str) -> Result<Option<Date>, jiff::Error> {
    let value = value.trim();

    if value.is_empty() {
        return Ok(None);
    }

    Date::strptime(DATE_FORMAT, value).map(Some)
}

pub fn day_start(date: Date) -> DateTime {
    let utc = date
        .to_zoned(berlin())
        .map(|zoned| zoned.with_time_zone(TimeZone::UTC).datetime())
        .unwrap_or_else(|_| date.to_datetime(jiff::civil::Time::midnight()));

    utc.into()
}

pub fn date_param(value: Option<String>, default: Date, field: &str, errors: &mut FieldErrors) -> String {
    let Some(value) = value else {
        return default.strftime(DATE_FORMAT).to_string();
    };

    if parse_date(&value).is_err() {
        errors.add(field, "ist kein gültiges Datum");
    }

    value
}

pub fn visible_sections(state: &AppState, ctx: &Ctx) -> Vec<Arc<SearchSection>> {
    sections::visible_sections(&state.search_sections(), &ctx.visible_forums)
}

pub fn list_filter(state: &AppState, ctx: &Ctx, term: &str) -> Option<Filter> {
    let term = term.trim();

    if term.is_empty() {
        return None;
    }

    Some(Filter {
        query: query::parse(term),
        sections: sections::forum_section_ids(&visible_sections(state, ctx)),
        start: None,
        end: None,
    })
}
