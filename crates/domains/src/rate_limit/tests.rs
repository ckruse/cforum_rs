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
use std::time::Duration;

use pretty_assertions::assert_eq;

use super::*;

#[tokio::test]
async fn hit_allows_up_to_max() {
    let limiter = RateLimiter::new(3, Duration::from_secs(60));

    assert_eq!(limiter.hit("a").await, Ok(()));
    assert_eq!(limiter.hit("a").await, Ok(()));
    assert_eq!(limiter.hit("a").await, Ok(()));
    assert!(limiter.hit("a").await.is_err());
    assert!(limiter.hit("a").await.is_err());
}

#[tokio::test]
async fn retry_after_is_within_window() {
    let window = Duration::from_secs(60);
    let limiter = RateLimiter::new(1, window);

    limiter.hit("a").await.unwrap();
    let retry_after = limiter.hit("a").await.unwrap_err();

    assert!(retry_after <= window);
    assert!(retry_after > Duration::from_secs(50));
}

#[tokio::test]
async fn reset_clears_only_the_given_key() {
    let limiter = RateLimiter::new(1, Duration::from_secs(60));

    limiter.hit("a").await.unwrap();
    limiter.hit("b").await.unwrap();
    assert!(limiter.hit("a").await.is_err());

    limiter.reset("a").await;

    assert_eq!(limiter.hit("a").await, Ok(()));
    assert!(limiter.hit("b").await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_hits_share_one_window() {
    let limiter = Arc::new(RateLimiter::new(10, Duration::from_secs(60)));

    let handles = (0..50)
        .map(|_| {
            let limiter = limiter.clone();
            tokio::spawn(async move { limiter.hit("a").await })
        })
        .collect::<Vec<_>>();

    let mut allowed = 0;
    for handle in handles {
        if handle.await.unwrap().is_ok() {
            allowed += 1;
        }
    }

    assert_eq!(10, allowed);
}

#[test]
fn ip_key_keeps_ipv4() {
    assert_eq!(ip_key(IpAddr::V4(Ipv4Addr::new(192, 168, 0, 17))), "192.168.0.17");
}

#[test]
fn ip_key_masks_ipv6_to_64() {
    let a: Ipv6Addr = "fd00:1:2:3:aaaa:bbbb:cccc:dddd".parse().unwrap();
    let b: Ipv6Addr = "fd00:1:2:3::1".parse().unwrap();

    assert_eq!(ip_key(IpAddr::V6(a)), "fd00:1:2:3::/64");
    assert_eq!(ip_key(IpAddr::V6(a)), ip_key(IpAddr::V6(b)));
}

#[test]
fn ip_key_treats_mapped_ipv4_as_ipv4() {
    let mapped: Ipv6Addr = "::ffff:192.168.0.17".parse().unwrap();

    assert_eq!(ip_key(IpAddr::V6(mapped)), "192.168.0.17");
}
