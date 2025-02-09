use jiff::civil::date;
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

#[test]
fn group_years_newest_year_first_months_ascending() {
    let months = [date(2023, 3, 1), date(2023, 1, 1), date(2023, 12, 1), date(2024, 7, 1)];

    assert_eq!(vec![(2024, vec![7]), (2023, vec![1, 3]), (2023, vec![12])], group_years(&months));
}

#[test]
fn split_month_name_after_three_chars() {
    assert_eq!(("Jan", "uar"), split_month_name("Januar"));
    assert_eq!(("Mär", "z"), split_month_name("März"));
    assert_eq!(("Mai", ""), split_month_name("Mai"));
}
