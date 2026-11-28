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

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use axum::http::HeaderValue;
use pretty_assertions::assert_eq;

use super::*;

const PROXY: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const CLIENT: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 0, 17));
const OTHER: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 0, 23));

fn config_with_proxy() -> Config {
    let mut config = cf_fixtures::config();
    config.trusted_proxies = vec![PROXY, IpAddr::V6(Ipv6Addr::LOCALHOST)];
    config
}

fn headers_with_real_ip(value: &'static str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("x-real-ip", HeaderValue::from_static(value));
    headers
}

#[test]
fn untrusted_peer_cannot_spoof_real_ip() {
    let config = config_with_proxy();

    assert_eq!(resolve(&config, CLIENT, &headers_with_real_ip("192.168.0.23")), CLIENT);
}

#[test]
fn trusted_proxy_uses_real_ip() {
    let config = config_with_proxy();

    assert_eq!(resolve(&config, PROXY, &headers_with_real_ip("192.168.0.23")), OTHER);
}

#[test]
fn trusted_proxy_without_header_falls_back_to_peer() {
    let config = config_with_proxy();

    assert_eq!(resolve(&config, PROXY, &HeaderMap::new()), PROXY);
}

#[test]
fn trusted_proxy_with_invalid_header_falls_back_to_peer() {
    let config = config_with_proxy();

    assert_eq!(resolve(&config, PROXY, &headers_with_real_ip("not-an-ip")), PROXY);
    assert_eq!(resolve(&config, PROXY, &headers_with_real_ip("192.168.0.17, 192.168.0.23")), PROXY);
}

#[test]
fn trusted_proxy_as_mapped_ipv4_uses_real_ip() {
    let config = config_with_proxy();
    let peer: IpAddr = "::ffff:127.0.0.1".parse().unwrap();

    assert_eq!(resolve(&config, peer, &headers_with_real_ip("192.168.0.23")), OTHER);
}
