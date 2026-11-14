use pretty_assertions::assert_eq;

use super::*;

#[test]
fn cut_teaser_stops_at_first_paragraph_or_more_marker() {
    let cases = [
        ("<p>one</p>\n<p>two</p>", "<p>one</p>"),
        ("<p> </p>\n<p>one</p>\n<p>two</p>", "\n<p>one</p>"),
        ("<h2>x</h2>\n<!--more-->\n<p>two</p>", "<h2>x</h2>\n"),
        ("<p>one\n<!--more-->\nrest</p>", "<p>one\n"),
        ("<h2>x</h2>", "<h2>x</h2>"),
    ];

    for (html, expected) in cases {
        assert_eq!(expected, cut_teaser(html), "{html}");
    }
}

#[test]
fn numeric_month_maps_to_month_slug() {
    assert_eq!(Some("jan"), numeric_month("1"));
    assert_eq!(Some("dec"), numeric_month("12"));
    assert_eq!(Some("mar"), numeric_month("03"));

    for value in ["0", "13", "jan", "", "-1"] {
        assert_eq!(None, numeric_month(value), "{value}");
    }
}
