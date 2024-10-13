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

    #[test]
    fn reject_json_array() {
        assert!(serde_json::from_str::<Config>(r#"{"values":["a","b","c"]}"#).is_err());
    }
}
