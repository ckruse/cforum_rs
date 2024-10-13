use serde::{Deserialize, Deserializer, Serializer};

pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;

    Ok(split_lines(&value))
}

pub(super) fn split_lines(value: &str) -> Vec<String> {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn serialize<S>(values: &[String], serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_str(&values.join("\r\n"))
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
    fn deserialize_crlf_separated() {
        let config: Config = serde_json::from_str(r#"{"values":"a\\.de\r\nb.de\r\nc"}"#).unwrap();

        assert_eq!(config.values, vec![r"a\.de", "b.de", "c"]);
    }

    #[test]
    fn deserialize_lf_separated_with_blank_lines() {
        let config: Config = serde_json::from_str(r#"{"values":" a \n\n b\n"}"#).unwrap();

        assert_eq!(config.values, vec!["a", "b"]);
    }

    #[test]
    fn deserialize_empty_string() {
        let config: Config = serde_json::from_str(r#"{"values":""}"#).unwrap();

        assert!(config.values.is_empty());
    }

    #[test]
    fn serialize_crlf_separated() {
        let config = Config {
            values: vec!["a".to_string(), "b".to_string()],
        };

        assert_eq!(serde_json::to_string(&config).unwrap(), r#"{"values":"a\r\nb"}"#);
    }
}
