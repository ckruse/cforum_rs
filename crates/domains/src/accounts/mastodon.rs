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

use url::{Host, Url};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MastodonAccount {
    pub handle: String,
    pub url: String,
    pub host: String,
}

pub fn parse_mastodon(input: &str) -> Option<MastodonAccount> {
    let input = input.trim();

    if input.starts_with("http://") || input.starts_with("https://") {
        from_url(input)
    } else {
        from_handle(input)
    }
}

fn from_handle(input: &str) -> Option<MastodonAccount> {
    let input = input.strip_prefix('@').unwrap_or(input);
    let (user, host) = input.split_once('@')?;

    account(user, host)
}

pub fn parse_instance(input: &str) -> Option<String> {
    let input = input.trim();

    if input.starts_with("http://") || input.starts_with("https://") {
        let url = plain_url(input)?;

        if url.path() != "/" {
            return None;
        }

        return valid_domain(url.host_str()?);
    }

    if input.contains('@') {
        return parse_mastodon(input).map(|account| account.host);
    }

    valid_domain(input.strip_suffix('/').unwrap_or(input))
}

fn plain_url(input: &str) -> Option<Url> {
    let url = Url::parse(input).ok()?;

    if url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }

    Some(url)
}

fn from_url(input: &str) -> Option<MastodonAccount> {
    let url = plain_url(input)?;

    let path = url.path().strip_suffix('/').unwrap_or(url.path());
    let user = path.strip_prefix("/@")?;

    account(user, url.host_str()?)
}

fn account(user: &str, host: &str) -> Option<MastodonAccount> {
    if !valid_user(user) {
        return None;
    }

    let domain = valid_domain(host)?;

    Some(MastodonAccount {
        handle: format!("@{user}@{domain}"),
        url: format!("https://{domain}/@{user}"),
        host: domain,
    })
}

fn valid_domain(host: &str) -> Option<String> {
    let Ok(Host::Domain(domain)) = Host::parse(host) else {
        return None;
    };

    if !domain.contains('.') || domain.starts_with('.') || domain.ends_with('.') {
        return None;
    }

    Some(domain)
}

fn valid_user(user: &str) -> bool {
    !user.is_empty()
        && !user.starts_with('.')
        && !user.ends_with('.')
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}
