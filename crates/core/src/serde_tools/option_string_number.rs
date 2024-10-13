use std::fmt::Display;
use std::str::FromStr;

use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Deserialize)]
#[serde(untagged)]
enum NumberOrString<T> {
    Number(T),
    String(String),
}

pub fn deserialize<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + FromStr,
    T::Err: Display,
{
    match Option::<NumberOrString<T>>::deserialize(deserializer)? {
        None => Ok(None),
        Some(NumberOrString::Number(value)) => Ok(Some(value)),
        Some(NumberOrString::String(value)) => {
            let value = value.trim();

            if value.is_empty() {
                return Ok(None);
            }

            value.parse().map(Some).map_err(D::Error::custom)
        }
    }
}

pub fn serialize<S, T>(value: &Option<T>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
    T: Serialize,
{
    value.serialize(serializer)
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Config {
        #[serde(default, with = "super")]
        value: Option<i64>,
    }

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct FloatConfig {
        #[serde(default, with = "super")]
        value: Option<f64>,
    }

    #[test]
    fn deserialize_number() {
        for (json, expected) in [
            (r#"{"value":"30"}"#, Some(30)),
            (r#"{"value":" 30 "}"#, Some(30)),
            (r#"{"value":"-1"}"#, Some(-1)),
            (r#"{"value":30}"#, Some(30)),
            (r#"{"value":""}"#, None),
            (r#"{"value":null}"#, None),
        ] {
            let config: Config = serde_json::from_str(json).unwrap();
            assert_eq!(config.value, expected);
        }
    }

    #[test]
    fn deserialize_float() {
        for (json, expected) in [
            (r#"{"value":"0.9"}"#, Some(0.9)),
            (r#"{"value":1}"#, Some(1.0)),
            (r#"{"value":0.9}"#, Some(0.9)),
        ] {
            let config: FloatConfig = serde_json::from_str(json).unwrap();
            assert_eq!(config.value, expected);
        }
    }

    #[test]
    fn serialize_number() {
        for (value, expected) in [(Some(30), r#"{"value":30}"#), (None, r#"{"value":null}"#)] {
            let config = Config { value };
            assert_eq!(serde_json::to_string(&config).unwrap(), expected);
        }
    }

    #[test]
    fn reject_invalid_values() {
        for json in [r#"{"value":"abc"}"#, r#"{"value":"1.5"}"#, r#"{"value":true}"#] {
            assert!(serde_json::from_str::<Config>(json).is_err());
        }
    }
}
