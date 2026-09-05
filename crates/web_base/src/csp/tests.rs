use cf_fixtures::OptionsBuilder;
use pretty_assertions::assert_eq;

use super::OwnAssets;

#[test]
fn own_assets_contain_file_origins_and_inline_hashes() {
    let options = OptionsBuilder::new()
        .own_js_file(Some("https://example.org:8443/js/my.js?v=2".to_owned()))
        .own_js(Some("alert(1);".to_owned()))
        .own_css(Some("body { color: hotpink }".to_owned()))
        .build();

    let own = OwnAssets::from_settings(&options).unwrap();

    assert_eq!(
        vec![
            "https://example.org:8443".to_owned(),
            "'sha256-5jFwrAK0UV47oFbVg/iCCBbxD8X1w+QvoOUepu4C2YA='".to_owned()
        ],
        own.script
    );
    assert_eq!(vec!["'sha256-nGAQkDzAE5x+fJ+g9N87YQmK26qTaIQJS4IPRiLR5yM='".to_owned()], own.style);
}
