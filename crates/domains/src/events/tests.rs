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

use super::*;

#[test]
fn parses_local_input_as_utc() {
    let winter = parse_local_time("2026-12-01T18:30").unwrap();
    let summer = parse_local_time("2026-07-01 18:30").unwrap();

    assert_eq!("2026-12-01T17:30:00", winter.to_jiff().to_string());
    assert_eq!("2026-07-01T16:30:00", summer.to_jiff().to_string());
}
