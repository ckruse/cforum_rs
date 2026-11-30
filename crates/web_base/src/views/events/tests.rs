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

use jiff::civil::date;
use pretty_assertions::assert_eq;

use super::*;

fn event(location: Option<&str>, maps_link: Option<&str>) -> Event {
    Event {
        event_id: 1,
        name: "Treffen".to_owned(),
        description: String::new(),
        location: location.map(str::to_owned),
        maps_link: maps_link.map(str::to_owned),
        start_date: date(2026, 5, 1).into(),
        end_date: date(2026, 5, 3).into(),
        visible: true,
    }
}

#[test]
fn map_url_uses_only_http_links_and_falls_back_to_openstreetmap() {
    let linked = event(Some("Steinfurt"), Some("https://maps.example.org/x"));
    let unsafe_link = event(Some("Köln & Bonn"), Some("javascript:alert(1)"));

    assert_eq!(Some("https://maps.example.org/x".to_owned()), map_url(&linked));
    assert_eq!(Some("https://www.openstreetmap.org/search?query=K%C3%B6ln+%26+Bonn".to_owned()), map_url(&unsafe_link));
}
