/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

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
