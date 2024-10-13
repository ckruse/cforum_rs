use serde::{Deserialize, Deserializer, Serializer};

#[derive(Deserialize)]
#[serde(untagged)]
enum YesNo {
    Bool(bool),
    String(String),
}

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
        for json in [r#"{"enabled":"invalid"}"#, r#"{"enabled":1}"#] {
            assert!(serde_json::from_str::<Config>(json).is_err());
        }
    }
}
