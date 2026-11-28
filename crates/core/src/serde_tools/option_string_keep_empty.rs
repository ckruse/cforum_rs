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

pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer)
}

pub fn serialize<S>(value: &Option<String>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match value {
        Some(value) => serializer.serialize_str(value),
        None => serializer.serialize_none(),
    }
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Config {
        #[serde(default, with = "super")]
        value: Option<String>,
    }

    #[test]
    fn deserialize_keeps_empty_strings() {
        for (json, expected) in [
            (r#"{"value":"foo"}"#, Some("foo")),
            (r#"{"value":""}"#, Some("")),
            (r#"{"value":null}"#, None),
            ("{}", None),
        ] {
            let config: Config = serde_json::from_str(json).unwrap();
            assert_eq!(config.value.as_deref(), expected);
        }
    }

    #[test]
    fn serialize_empty_string() {
        let config = Config {
            value: Some(String::new()),
        };

        assert_eq!(serde_json::to_string(&config).unwrap(), r#"{"value":""}"#);
    }
}
