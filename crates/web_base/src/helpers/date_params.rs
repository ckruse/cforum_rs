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
