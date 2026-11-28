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

use super::name_variants;

#[test]
fn name_variants_drop_words_and_punctuation_from_the_end() {
    assert_eq!(
        name_variants("Rolf B, wie geht's?"),
        vec![
            "Rolf B, wie geht's?",
            "Rolf B, wie geht's",
            "Rolf B, wie geht'",
            "Rolf B, wie geht",
            "Rolf B, wie",
            "Rolf B,",
            "Rolf B",
            "Rolf"
        ]
    );
}

#[test]
fn name_variants_of_blank_text_are_empty() {
    assert!(name_variants("   ").is_empty());
}
