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

use pretty_assertions::assert_eq;

use super::image_sources;

#[test]
fn finds_images_outside_of_code() {
    let markdown = "[![Ein Bild](/images/x.png?size=medium)](/images/x.png)\n\n```\n![code](/images/y.png)\n```\n\n- ![extern](https://example.org/a.png?a=1&b=2)";

    assert_eq!(vec!["/images/x.png?size=medium", "https://example.org/a.png?a=1&b=2"], image_sources(markdown));
}
