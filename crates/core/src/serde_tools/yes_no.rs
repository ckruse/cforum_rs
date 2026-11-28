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

use serde::de::Error;
use serde::{Deserialize, Deserializer, Serializer};

#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum YesNo {
    Bool(bool),
    String(String),
}

pub fn deserialize<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    match YesNo::deserialize(deserializer)? {
        YesNo::Bool(value) => Ok(value),
        YesNo::String(value) => match value.as_str() {
            "yes" => Ok(true),
            "no" => Ok(false),
            _ => Err(D::Error::unknown_variant(&value, &["yes", "no"])),
        },
    }
}

pub fn serialize<S>(value: &bool, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_str(if *value { "yes" } else { "no" })
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Config {
        #[serde(default, with = "super")]
        enabled: bool,
    }

    #[test]
    fn deserialize_yes_no() {
        let yes: Config = serde_json::from_str(r#"{"enabled":"yes"}"#).unwrap();
        let no: Config = serde_json::from_str(r#"{"enabled":"no"}"#).unwrap();

        assert!(yes.enabled);
        assert!(!no.enabled);
    }

    #[test]
    fn deserialize_legacy_bool() {
        let yes: Config = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        let no: Config = serde_json::from_str(r#"{"enabled":false}"#).unwrap();

        assert!(yes.enabled);
        assert!(!no.enabled);
    }

    #[test]
    fn serialize_as_yes_no() {
        let yes = Config { enabled: true };
        let no = Config { enabled: false };

        assert_eq!(serde_json::to_string(&yes).unwrap(), r#"{"enabled":"yes"}"#);
        assert_eq!(serde_json::to_string(&no).unwrap(), r#"{"enabled":"no"}"#);
    }

    #[test]
    fn reject_invalid_values() {
        for json in [r#"{"enabled":"invalid"}"#, r#"{"enabled":null}"#, r#"{"enabled":1}"#] {
            assert!(serde_json::from_str::<Config>(json).is_err());
        }
    }
}
