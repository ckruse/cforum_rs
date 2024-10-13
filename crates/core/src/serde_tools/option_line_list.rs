use serde::{Deserialize, Deserializer, Serializer};

fn split_lines(value: &str) -> Vec<String> {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;

    Ok(value.as_deref().map(split_lines))
}

pub fn serialize<S>(values: &Option<Vec<String>>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match values {
        Some(values) => serializer.serialize_str(&values.join("\r\n")),
        None => serializer.serialize_none(),
    }
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Config {
        #[serde(default, with = "super")]
        values: Option<Vec<String>>,
    }

    #[test]
    fn deserialize_crlf_separated() {
        let config: Config = serde_json::from_str(r#"{"values":"a\\.de\r\nb.de\r\nc"}"#).unwrap();

        assert_eq!(config.values, Some(vec![r"a\.de".to_string(), "b.de".to_string(), "c".to_string()]));
    }

    #[test]
    fn deserialize_lf_separated_with_blank_lines() {
        let config: Config = serde_json::from_str(r#"{"values":" a \n\n b\n"}"#).unwrap();

        assert_eq!(config.values, Some(vec!["a".to_string(), "b".to_string()]));
    }

    #[test]
    fn deserialize_empty_string_as_explicit_empty_list() {
        let config: Config = serde_json::from_str(r#"{"values":""}"#).unwrap();

        assert_eq!(config.values, Some(Vec::new()));
    }

    #[test]
    fn deserialize_null_and_missing_as_none() {
        for json in [r#"{"values":null}"#, "{}"] {
            let config: Config = serde_json::from_str(json).unwrap();
            assert_eq!(config.values, None);
        }
    }

    #[test]
    fn serialize_values() {
        for (values, expected) in [
            (Some(vec!["a".to_string(), "b".to_string()]), r#"{"values":"a\r\nb"}"#),
            (Some(Vec::new()), r#"{"values":""}"#),
            (None, r#"{"values":null}"#),
        ] {
            let config = Config { values };
            assert_eq!(serde_json::to_string(&config).unwrap(), expected);
        }
    }

    #[test]
    fn reject_invalid_values() {
        for json in [r#"{"values":1}"#, r#"{"values":["a","b"]}"#] {
            assert!(serde_json::from_str::<Config>(json).is_err());
        }
    }
}
