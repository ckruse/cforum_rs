use pretty_assertions::assert_eq;

use super::name_variants;

#[test]
fn name_variants_drop_words_and_punctuation_from_the_end() {
    assert_eq!(
        name_variants("Rolf B, wie geht's?"),
        vec![
            "Rolf B, wie geht's?",
            "Rolf B, wie geht's",
            "Rolf B, wie geht'",
            "Rolf B, wie geht",
            "Rolf B, wie",
            "Rolf B,",
            "Rolf B",
            "Rolf"
        ]
    );
}

#[test]
fn name_variants_of_blank_text_are_empty() {
    assert!(name_variants("   ").is_empty());
}
