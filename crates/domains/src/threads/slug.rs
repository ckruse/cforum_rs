use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::slug::slugify;

#[cfg(test)]
mod tests;

const MAX_LENGTH: usize = 255;

pub fn thread_slug(now: Timestamp, subject: &str, attempt: u32) -> String {
    let name = slugify(subject).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let number = if attempt == 0 {
        String::new()
    } else {
        format!("{attempt}-")
    };

    format!("{}{number}{name}", date_prefix(now))
        .chars()
        .take(MAX_LENGTH)
        .collect()
}

fn date_prefix(now: Timestamp) -> String {
    let tz = TimeZone::get("Europe/Berlin").unwrap_or(TimeZone::UTC);

    now.to_zoned(tz)
        .strftime("/%Y/%b/%-d/")
        .to_string()
        .to_ascii_lowercase()
}
