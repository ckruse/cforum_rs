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

fn event(location: Option<&str>, maps_link: Option<&str>, coordinates: Option<(f64, f64)>) -> Event {
    Event {
        event_id: 1,
        name: "Treffen".to_owned(),
        description: String::new(),
        location: location.map(str::to_owned),
        maps_link: maps_link.map(str::to_owned),
        start_date: date(2026, 5, 1).into(),
        end_date: date(2026, 5, 3).into(),
        visible: true,
        latitude: coordinates.map(|(latitude, _)| latitude),
        longitude: coordinates.map(|(_, longitude)| longitude),
    }
}

#[test]
fn map_url_uses_only_http_links_and_falls_back_to_openstreetmap() {
    let linked = event(Some("Steinfurt"), Some("https://maps.example.org/x"), None);
    let unsafe_link = event(Some("Köln & Bonn"), Some("javascript:alert(1)"), None);

    assert_eq!(Some("https://maps.example.org/x".to_owned()), map_url(&linked));
    assert_eq!(Some("https://www.openstreetmap.org/search?query=K%C3%B6ln+%26+Bonn".to_owned()), map_url(&unsafe_link));
}

#[test]
fn map_url_prefers_coordinates_over_legacy_link() {
    let located = event(Some("Santa Fe"), Some("https://maps.example.org/x"), Some((-31.6333, -60.7)));

    assert_eq!(
        Some("https://www.openstreetmap.org/?mlat=-31.6333&mlon=-60.7#map=16/-31.6333/-60.7".to_owned()),
        map_url(&located)
    );
}

#[test]
fn map_url_is_missing_without_link_location_and_coordinates() {
    assert_eq!(None, map_url(&event(None, None, None)));
}

#[test]
fn coordinates_require_latitude_and_longitude() {
    let mut half = event(None, None, Some((52.1, 7.3)));
    half.longitude = None;

    assert_eq!(
        Some(Coordinates {
            latitude: 52.1,
            longitude: 7.3
        }),
        coordinates(&event(None, None, Some((52.1, 7.3))))
    );
    assert_eq!(None, coordinates(&half));
}
