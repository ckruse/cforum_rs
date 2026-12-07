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

use std::net::{IpAddr, Ipv6Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use moka::future::Cache;

#[cfg(test)]
mod tests;

const MAX_KEYS: u64 = 100_000;

#[derive(Debug)]
struct Window {
    started: Instant,
    count: AtomicU32,
}

#[derive(Debug)]
pub struct RateLimiter {
    hits: Cache<String, Arc<Window>>,
    max: u32,
    window: Duration,
}

impl RateLimiter {
    pub fn new(max: u32, window: Duration) -> Self {
        let hits = Cache::builder().max_capacity(MAX_KEYS).time_to_live(window).build();

        Self { hits, max, window }
    }

    pub async fn hit(&self, key: &str) -> Result<(), Duration> {
        let window = self
            .hits
            .get_with_by_ref(key, async {
                Arc::new(Window {
                    started: Instant::now(),
                    count: AtomicU32::new(0),
                })
            })
            .await;

        if window.count.fetch_add(1, Ordering::Relaxed) >= self.max {
            return Err(self.retry_after(&window));
        }

        Ok(())
    }

    pub async fn reset(&self, key: &str) {
        self.hits.invalidate(key).await;
    }

    fn retry_after(&self, window: &Window) -> Duration {
        self.window.saturating_sub(window.started.elapsed())
    }
}

pub fn ip_key(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.to_string(),

        IpAddr::V6(v6) => {
            let prefix = Ipv6Addr::from_bits(v6.to_bits() & !(u128::MAX >> 64));
            format!("{prefix}/64")
        }
    }
}

#[derive(Debug, Clone)]
pub struct RateLimits {
    pub register_ip: Arc<RateLimiter>,
    pub attend_ip: Arc<RateLimiter>,
    pub register_resend_ip: Arc<RateLimiter>,
    pub register_confirm_ip: Arc<RateLimiter>,
    pub login_ip: Arc<RateLimiter>,
    pub login_failures: Arc<RateLimiter>,
    pub login_account_failures: Arc<RateLimiter>,
    pub password_reset_ip: Arc<RateLimiter>,
    pub password_confirm_ip: Arc<RateLimiter>,
    pub password_change_ip: Arc<RateLimiter>,
    pub account_delete_ip: Arc<RateLimiter>,
    pub account_export_ip: Arc<RateLimiter>,
    pub post_ip: Arc<RateLimiter>,
    pub post_user: Arc<RateLimiter>,
    pub flag_ip: Arc<RateLimiter>,
    pub flag_user: Arc<RateLimiter>,
    pub frontend_errors_ip: Arc<RateLimiter>,
    pub live_frames_ip: Arc<RateLimiter>,
    pub live_connect_ip: Arc<RateLimiter>,
}

impl RateLimits {
    pub fn new() -> Self {
        Self::default()
    }
}

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);

impl Default for RateLimits {
    fn default() -> Self {
        Self {
            register_ip: Arc::new(RateLimiter::new(5, HOUR)),
            attend_ip: Arc::new(RateLimiter::new(5, HOUR)),
            register_resend_ip: Arc::new(RateLimiter::new(5, HOUR)),
            register_confirm_ip: Arc::new(RateLimiter::new(20, HOUR)),
            login_ip: Arc::new(RateLimiter::new(30, 15 * MINUTE)),
            login_failures: Arc::new(RateLimiter::new(10, 15 * MINUTE)),
            login_account_failures: Arc::new(RateLimiter::new(100, HOUR)),
            password_reset_ip: Arc::new(RateLimiter::new(5, HOUR)),
            password_confirm_ip: Arc::new(RateLimiter::new(20, HOUR)),
            password_change_ip: Arc::new(RateLimiter::new(10, HOUR)),
            account_delete_ip: Arc::new(RateLimiter::new(10, HOUR)),
            account_export_ip: Arc::new(RateLimiter::new(10, HOUR)),
            post_ip: Arc::new(RateLimiter::new(3, 10 * MINUTE)),
            post_user: Arc::new(RateLimiter::new(3, 10 * MINUTE)),
            flag_ip: Arc::new(RateLimiter::new(5, 10 * MINUTE)),
            flag_user: Arc::new(RateLimiter::new(5, 10 * MINUTE)),
            frontend_errors_ip: Arc::new(RateLimiter::new(30, 10 * MINUTE)),
            live_frames_ip: Arc::new(RateLimiter::new(300, MINUTE)),
            live_connect_ip: Arc::new(RateLimiter::new(60, MINUTE)),
        }
    }
}
