use pretty_assertions::assert_eq;

use super::slugify;

#[test]
fn slugify_transliterates_and_joins_words() {
    assert_eq!(Some("strasse-uber-die-brucke".to_owned()), slugify("Straße über die Brücke!"));
    assert_eq!(Some("float-left-mit-flexbox".to_owned()), slugify("  float:left mit  Flexbox?  "));
}

#[test]
fn slugify_returns_none_without_alphanumerics() {
    assert_eq!(None, slugify("?!… –"));
}
