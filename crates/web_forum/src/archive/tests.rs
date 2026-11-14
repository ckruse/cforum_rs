use pretty_assertions::assert_eq;

use super::*;

#[test]
fn parse_year_accepts_digits_only() {
    assert_eq!(Some(2005), parse_year("2005"));

    for invalid in ["", "20x5", "-1", "2005_1", "99999999999"] {
        assert_eq!(None, parse_year(invalid), "{invalid}");
    }
}

#[test]
fn parse_month_accepts_lowercase_names() {
    assert_eq!(Some(1), parse_month("jan"));
    assert_eq!(Some(12), parse_month("dec"));

    for invalid in ["", "01", "Jan", "foo", "january"] {
        assert_eq!(None, parse_month(invalid), "{invalid}");
    }
}
