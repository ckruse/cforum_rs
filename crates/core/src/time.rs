use jiff::Zoned;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff_sqlx::DateTime;

pub fn forum_tz() -> TimeZone {
    TimeZone::get("Europe/Berlin").unwrap_or(TimeZone::UTC)
}

pub fn today() -> Date {
    Zoned::now().with_time_zone(forum_tz()).date()
}

pub fn utc_midnight(date: Date) -> DateTime {
    date.to_zoned(forum_tz())
        .map(|zoned| zoned.with_time_zone(TimeZone::UTC).datetime())
        .unwrap_or_else(|_| date.to_datetime(Time::midnight()))
        .into()
}

pub fn local(value: &DateTime) -> Zoned {
    value
        .to_jiff()
        .to_zoned(TimeZone::UTC)
        .expect("UTC conversion never fails")
        .with_time_zone(forum_tz())
}
