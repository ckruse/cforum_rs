use pretty_assertions::assert_eq;
use serde::Deserialize;

use super::parse;

#[derive(Debug, Deserialize, PartialEq)]
struct Data {
    text: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[test]
fn normalizes_crlf_to_lf() {
    let data: Data = parse(b"text=a%0D%0Ab%0D%0A").unwrap();

    assert_eq!("a\nb\n", data.text);
}

#[test]
fn normalizes_lone_cr_to_lf() {
    let data: Data = parse(b"text=a%0Db%0d%0Ac").unwrap();

    assert_eq!("a\nb\nc", data.text);
}

#[test]
fn normalizes_unencoded_cr() {
    let data: Data = parse(b"text=a\r\nb").unwrap();

    assert_eq!("a\nb", data.text);
}

#[test]
fn keeps_encoded_percent_sequences() {
    let data: Data = parse(b"text=100%250D+%26+mehr").unwrap();

    assert_eq!("100%0D & mehr", data.text);
}

#[test]
fn keeps_repeated_fields() {
    let data: Data = parse(b"text=x&tags=a%0D%0Ab&tags=c").unwrap();

    assert_eq!(vec!["a\nb".to_owned(), "c".to_owned()], data.tags);
}

#[test]
fn keeps_pairs_in_order() {
    let pairs: Vec<(String, String)> = parse(b"b=1&a=x%0D%0Ay&b=2").unwrap();

    assert_eq!(
        vec![
            ("b".to_owned(), "1".to_owned()),
            ("a".to_owned(), "x\ny".to_owned()),
            ("b".to_owned(), "2".to_owned())
        ],
        pairs
    );
}
