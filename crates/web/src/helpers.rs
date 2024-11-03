use cf_domains::messages::Message;
use cf_domains::paths;
use cf_domains::threads::Thread;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use jiff_sqlx::DateTime;

use crate::middlewares::context::Ctx;

const FALLBACK_DATE_FORMAT: &str = "%d.%m.%Y %H:%M";
const SAME_DAY_FORMAT: &str = "%H:%M";
const SECONDS_PER_DAY: i64 = 24 * 60 * 60;

pub fn message_url(ctx: &Ctx, thread: &Thread, message: &Message) -> String {
    let forum = ctx.visible_forums.iter().find(|f| f.forum_id == thread.forum_id);
    paths::message_url(&ctx.config, forum, thread, message.message_id)
}

pub fn posting_date(ctx: &Ctx, value: &DateTime) -> String {
    format_posting_date(value, ctx.settings.date_format_index.as_deref(), Timestamp::now())
}

fn get_date_format(format: Option<&str>) -> &str {
    let Some(f) = format else {
        return FALLBACK_DATE_FORMAT;
    };

    if f.is_empty() {
        return FALLBACK_DATE_FORMAT;
    }

    f
}

pub fn format_posting_date(value: &DateTime, format: Option<&str>, now: Timestamp) -> String {
    let zoned = local(value);
    let format = if now.as_second() - zoned.timestamp().as_second() < SECONDS_PER_DAY {
        SAME_DAY_FORMAT
    } else {
        get_date_format(format)
    };

    jiff::fmt::strtime::format(format, &zoned)
        .or_else(|_| jiff::fmt::strtime::format(FALLBACK_DATE_FORMAT, &zoned))
        .unwrap_or_default()
}

pub fn iso_datetime(value: &DateTime) -> String {
    utc(value).timestamp().strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub fn relative_time(value: &DateTime) -> String {
    relative_time_at(value, Timestamp::now())
}

pub fn relative_time_at(value: &DateTime, now: Timestamp) -> String {
    let seconds = (now.as_second() - utc(value).timestamp().as_second()).max(0);
    let minutes = (seconds + 30) / 60;
    let per = |unit: i64| (minutes + unit / 2) / unit;

    match minutes {
        0..=1 => match seconds {
            0..=4 => "weniger als fünf Sekunden".to_owned(),
            5..=9 => "weniger als zehn Sekunden".to_owned(),
            10..=19 => "weniger als 20 Sekunden".to_owned(),
            20..=39 => "einer halben Minute".to_owned(),
            40..=59 => "weniger als einer Minute".to_owned(),
            _ => "etwa einer Minute".to_owned(),
        },
        2..=44 => format!("weniger als {} Minuten", ((minutes + 5) / 5 * 5).max(5)),
        45..=89 => "etwa einer Stunde".to_owned(),
        90..=1439 => format!("etwa {} Stunden", per(60)),
        1440..=2519 => "einem Tag".to_owned(),
        2520..=43_199 => format!("{} Tagen", per(1440)),
        43_200..=86_399 => "etwa einem Monat".to_owned(),
        86_400..=525_599 => format!("{} Monaten", per(43_200)),
        525_600..=1_051_199 => "einem Jahr".to_owned(),
        _ => format!("{} Jahren", per(525_600)),
    }
}

pub fn number<T: Copy + Into<i64>>(value: &T) -> String {
    let value: i64 = (*value).into();
    let digits = value.unsigned_abs().to_string();
    let mut result = String::with_capacity(digits.len() + digits.len() / 3 + 1);

    if value < 0 {
        result.push('-');
    }

    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            result.push('.');
        }

        result.push(c);
    }

    result
}

pub fn replies(count: usize) -> String {
    match count {
        0 => "keine Antworten".to_owned(),
        1 => "1 Antwort".to_owned(),
        n => format!("{} Antworten", number(&(n as i64))),
    }
}

pub fn unread_messages(count: &i64) -> String {
    match count {
        1 => "1 ungelesene Nachricht".to_owned(),
        n => format!("{} ungelesene Nachrichten", number(n)),
    }
}

pub fn threads(count: &i64) -> String {
    match count {
        1 => "1 Thread".to_owned(),
        n => format!("{} Threads", number(n)),
    }
}

fn utc(value: &DateTime) -> Zoned {
    value
        .to_jiff()
        .to_zoned(TimeZone::UTC)
        .expect("UTC conversion never fails")
}

fn local(value: &DateTime) -> Zoned {
    let zoned = utc(value);

    match TimeZone::get("Europe/Berlin") {
        Ok(tz) => zoned.with_time_zone(tz),
        Err(_) => zoned,
    }
}
