use pretty_assertions::assert_eq;

use super::image_sources;

#[test]
fn finds_images_outside_of_code() {
    let markdown = "[![Ein Bild](/images/x.png?size=medium)](/images/x.png)\n\n```\n![code](/images/y.png)\n```\n\n- ![extern](https://example.org/a.png?a=1&b=2)";

    assert_eq!(
        vec!["/images/x.png?size=medium", "https://example.org/a.png?a=1&b=2"],
        image_sources(markdown)
    );
}
