use cf_core::validations::FieldErrors;
use jiff::civil::Date;

const DATE_FORMAT: &str = "%Y-%m-%d";

pub fn parse_date(value: &str) -> Result<Option<Date>, jiff::Error> {
    let value = value.trim();

    if value.is_empty() {
        return Ok(None);
    }

    Date::strptime(DATE_FORMAT, value).map(Some)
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
