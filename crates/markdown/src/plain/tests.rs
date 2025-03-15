use pretty_assertions::assert_eq;

use super::plain;

#[test]
fn renders_plain_text() {
    assert_eq!(
        "lala\n\nba\nbu https://wwwtech.de/\n\nbar foo alt lulu\n",
        plain("# lala\n\n- ba\n- bu <https://wwwtech.de/>\n\nbar ![foo alt](https://wwwtech.de/img \"lulu\")")
    );
}
