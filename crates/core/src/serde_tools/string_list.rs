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

pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;

    if value.is_empty() {
        return Ok(Vec::new());
    }

    Ok(value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect())
}

pub fn serialize<S>(values: &[String], serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_str(&values.join(","))
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Config {
        #[serde(default, with = "super")]
        values: Vec<String>,
    }

    #[test]
    fn deserialize_comma_separated() {
        let config: Config = serde_json::from_str(r#"{"values":"a, b,c"}"#).unwrap();

        assert_eq!(config.values, vec!["a", "b", "c"]);
    }

    #[test]
    fn deserialize_empty_string() {
        let config: Config = serde_json::from_str(r#"{"values":""}"#).unwrap();

        assert!(config.values.is_empty());
    }

    #[test]
    fn serialize_comma_separated() {
        let config = Config {
            values: vec!["a".into(), "b".into(), "c".into()],
        };

        assert_eq!(serde_json::to_string(&config).unwrap(), r#"{"values":"a,b,c"}"#);
    }
}
