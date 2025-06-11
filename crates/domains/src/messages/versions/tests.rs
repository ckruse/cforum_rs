use pretty_assertions::assert_eq;

use super::{Part, PartKind, diff};

#[test]
fn diff_merges_neighbouring_words_of_the_same_kind() {
    let parts = diff("eins zwei drei", "eins vier fünf drei");

    assert_eq!(
        vec![
            Part {
                kind: PartKind::Same,
                text: "eins ".to_owned()
            },
            Part {
                kind: PartKind::Removed,
                text: "zwei".to_owned()
            },
            Part {
                kind: PartKind::Added,
                text: "vier fünf".to_owned()
            },
            Part {
                kind: PartKind::Same,
                text: " drei".to_owned()
            },
        ],
        parts
    );
}

#[test]
fn diff_removes_a_single_line_break_of_a_blank_line() {
    let parts = diff("Hallo,\n\n\nText", "Hallo,\n\nText");

    assert_eq!(
        vec![
            Part {
                kind: PartKind::Same,
                text: "Hallo,\n\n".to_owned()
            },
            Part {
                kind: PartKind::Removed,
                text: "\n".to_owned()
            },
            Part {
                kind: PartKind::Same,
                text: "Text".to_owned()
            },
        ],
        parts
    );
}
