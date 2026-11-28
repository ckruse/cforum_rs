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

use serde::{Deserialize, Deserializer, Serializer};

use super::yes_no::YesNo;

pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<bool>, D::Error>
where
    D: Deserializer<'de>,
{
    use serde::de::Error;

    let value = Option::<YesNo>::deserialize(deserializer)?;

    match value {
        None => Ok(None),
        Some(YesNo::Bool(value)) => Ok(Some(value)),
        Some(YesNo::String(value)) => match value.as_str() {
            "yes" => Ok(Some(true)),
            "no" => Ok(Some(false)),
            _ => Err(D::Error::unknown_variant(&value, &["yes", "no"])),
        },
    }
}

pub fn serialize<S>(value: &Option<bool>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match value {
        Some(true) => serializer.serialize_str("yes"),
        Some(false) => serializer.serialize_str("no"),
        None => serializer.serialize_none(),
    }
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Config {
        #[serde(default, with = "super")]
        enabled: Option<bool>,
    }

    #[test]
    fn deserialize_yes_no() {
        for (json, expected) in [
            (r#"{"enabled":"yes"}"#, Some(true)),
            (r#"{"enabled":"no"}"#, Some(false)),
            (r#"{"enabled":true}"#, Some(true)),
            (r#"{"enabled":false}"#, Some(false)),
            (r#"{"enabled":null}"#, None),
        ] {
            let config: Config = serde_json::from_str(json).unwrap();
            assert_eq!(config.enabled, expected);
        }
    }

    #[test]
    fn serialize_yes_no() {
        for (value, expected) in [
            (Some(true), r#"{"enabled":"yes"}"#),
            (Some(false), r#"{"enabled":"no"}"#),
            (None, r#"{"enabled":null}"#),
        ] {
            let config = Config { enabled: value };
            assert_eq!(serde_json::to_string(&config).unwrap(), expected);
        }
    }

    #[test]
    fn reject_invalid_values() {
        assert!(serde_json::from_str::<Config>(r#"{"enabled":"invalid"}"#).is_err());
    }
}
