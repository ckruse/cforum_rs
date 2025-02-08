use super::decode;

#[test]
fn named_numeric_and_invalid_entities() {
    assert_eq!(decode("Tom &amp; Jerry &lt;b&gt; &quot;x&quot;"), "Tom & Jerry <b> \"x\"");
    assert_eq!(decode("&#161;Ay &#337; &#x151; &#X151; &#+65;"), "¡Ay ő ő &#X151; A");
    assert_eq!(
        decode("&#-65; &#xD800; &#1114112; &#; &#x; &amp &unknown;"),
        "&#-65; &#xD800; &#1114112; &#; &#x; &amp &unknown;"
    );
    assert_eq!(decode("&&amp;amp;"), "&&amp;");
    assert_eq!(decode("&euro;&nbsp;&Auml;"), "€\u{a0}Ä");
    assert_eq!(decode("&AMP;"), "&AMP;", "names are case-sensitive");
}
