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
    assert_eq!(decode("a&#0;b&#x0;c"), "a\u{FFFD}b\u{FFFD}c");
    assert_eq!(decode("&AMP;"), "&AMP;", "names are case-sensitive");
}
