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

use crate::CoreError;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldError {
    pub field: String,
    pub error: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldErrors(Vec<FieldError>);

impl FieldErrors {
    pub fn new() -> Self {
        Self(vec![])
    }

    pub fn add(&mut self, field: &str, message: impl Into<String>) {
        self.0.push(FieldError {
            field: field.to_owned(),
            error: message.into(),
        });
    }

    pub fn merge(&mut self, other: FieldErrors) {
        self.0.extend(other.0);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, field: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter(|e| e.field == field)
            .map(|e| e.error.as_str())
            .collect()
    }

    pub fn into_result(self) -> Result<(), CoreError> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(CoreError::Validation(self))
        }
    }
}

fn present(value: Option<&str>) -> Option<&str> {
    value.filter(|v| !v.chars().all(|c| c.is_whitespace() || is_format_char(c)))
}

pub(crate) fn is_format_char(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{FEFF}'
            | '\u{FFA0}'
    )
}

pub fn min_length(errors: &mut FieldErrors, field: &str, value: Option<&str>, min: usize, msg: &str) {
    let Some(value) = present(value) else {
        return;
    };

    if value.chars().filter(|c| !is_format_char(*c)).count() < min {
        errors.add(field, msg);
    }
}

pub fn max_length(errors: &mut FieldErrors, field: &str, value: Option<&str>, max: usize, msg: &str) {
    let Some(value) = value else {
        return;
    };

    if value.chars().count() > max {
        errors.add(field, msg);
    }
}

pub fn confirmation(errors: &mut FieldErrors, field: &str, value: Option<&str>, confirmation: Option<&str>, msg: &str) {
    let Some(value) = present(value) else {
        return;
    };

    if present(confirmation) != Some(value) {
        errors.add(field, msg);
    }
}

pub fn required(errors: &mut FieldErrors, field: &str, value: Option<&str>, msg: &str) {
    if present(value).is_none() {
        errors.add(field, msg);
    }
}

pub fn email_format(errors: &mut FieldErrors, field: &str, value: Option<&str>, msg: &str) {
    let Some(value) = present(value) else {
        return;
    };

    if !is_plausible_email(value) {
        errors.add(field, msg);
    }
}

fn is_plausible_email(value: &str) -> bool {
    if value.chars().any(char::is_whitespace) {
        return false;
    }

    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };

    !local.is_empty() && !domain.contains('@') && domain.contains('.') && domain.split('.').all(|part| !part.is_empty())
}

pub fn url_format(errors: &mut FieldErrors, field: &str, value: Option<&str>, msg_scheme: &str, msg_invalid: &str) {
    let Some(value) = present(value) else {
        return;
    };

    match url::Url::parse(value) {
        Ok(url) if !matches!(url.scheme(), "http" | "https") => errors.add(field, msg_scheme),
        Ok(_) => {}
        Err(_) => errors.add(field, msg_invalid),
    }
}

pub fn denylist(errors: &mut FieldErrors, field: &str, value: Option<&str>, patterns: &[String], msg: &str) {
    let Some(value) = present(value) else {
        return;
    };

    let denied = patterns
        .iter()
        .map(|pattern| pattern.trim())
        .filter(|pattern| !pattern.is_empty())
        .filter_map(|pattern| regex::RegexBuilder::new(pattern).case_insensitive(true).build().ok())
        .any(|regex| regex.is_match(value));

    if denied {
        errors.add(field, msg);
    }
}
