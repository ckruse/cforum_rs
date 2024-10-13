use serde::{Deserialize, Deserializer, Serializer};

pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;

    Ok(value.filter(|value| !value.trim().is_empty()))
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
    fn deserialize_string() {
        for (json, expected) in [
            (r#"{"value":"foo"}"#, Some("foo")),
            (r#"{"value":" foo\r\n"}"#, Some(" foo\r\n")),
            (r#"{"value":""}"#, None),
            (r#"{"value":" \r\n"}"#, None),
            (r#"{"value":null}"#, None),
        ] {
            let config: Config = serde_json::from_str(json).unwrap();
            assert_eq!(config.value.as_deref(), expected);
        }
    }

    #[test]
    fn serialize_string() {
        for (value, expected) in [(Some("foo"), r#"{"value":"foo"}"#), (None, r#"{"value":null}"#)] {
            let config = Config {
                value: value.map(str::to_string),
            };
            assert_eq!(serde_json::to_string(&config).unwrap(), expected);
        }
    }

    #[test]
    fn reject_invalid_values() {
        for json in [r#"{"value":1}"#, r#"{"value":true}"#] {
            assert!(serde_json::from_str::<Config>(json).is_err());
        }
    }
}
