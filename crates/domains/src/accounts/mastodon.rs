use url::{Host, Url};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MastodonAccount {
    pub handle: String,
    pub url: String,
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

fn from_url(input: &str) -> Option<MastodonAccount> {
    let url = Url::parse(input).ok()?;

    if url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }

    let path = url.path().strip_suffix('/').unwrap_or(url.path());
    let user = path.strip_prefix("/@")?;

    account(user, url.host_str()?)
}

fn account(user: &str, host: &str) -> Option<MastodonAccount> {
    if !valid_user(user) {
        return None;
    }

    let Ok(Host::Domain(domain)) = Host::parse(host) else {
        return None;
    };

    if !domain.contains('.') || domain.starts_with('.') || domain.ends_with('.') {
        return None;
    }

    Some(MastodonAccount {
        handle: format!("@{user}@{domain}"),
        url: format!("https://{domain}/@{user}"),
    })
}

fn valid_user(user: &str) -> bool {
    !user.is_empty()
        && !user.starts_with('.')
        && !user.ends_with('.')
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}
