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

use super::slugify;

#[test]
fn slugify_transliterates_and_joins_words() {
    assert_eq!(Some("strasse-uber-die-brucke".to_owned()), slugify("Straße über die Brücke!"));
    assert_eq!(Some("float-left-mit-flexbox".to_owned()), slugify("  float:left mit  Flexbox?  "));
}

#[test]
fn slugify_returns_none_without_alphanumerics() {
    assert_eq!(None, slugify("?!… –"));
}
