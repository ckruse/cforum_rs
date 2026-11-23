use std::sync::Arc;

use axum::http::{HeaderMap, header};
use cf_core::config::Config;
use cf_domains::forums::Forum;
use cf_domains::paths as domain_paths;
use serde::Deserialize;

#[cfg(test)]
mod tests;

#[derive(Debug, Default, Deserialize)]
pub struct ReturnTo {
    #[serde(default)]
    pub return_to: Option<String>,
}

pub fn return_url(
    config: &Config,
    forums: &[Arc<Forum>],
    headers: &HeaderMap,
    return_to: Option<&str>,
    fallback: &str,
    anchor: Option<&str>,
) -> String {
    with_anchor(return_target(config, forums, headers, return_to, fallback), anchor)
}

pub fn return_target<'a>(
    config: &Config,
    forums: &[Arc<Forum>],
    headers: &'a HeaderMap,
    return_to: Option<&'a str>,
    fallback: &'a str,
) -> &'a str {
    let referer = headers.get(header::REFERER).and_then(|value| value.to_str().ok());

    [return_to, referer]
        .into_iter()
        .flatten()
        .find(|url| is_own(config, forums, url))
        .unwrap_or(fallback)
}

pub fn with_anchor(url: &str, anchor: Option<&str>) -> String {
    let base = url.split_once('#').map_or(url, |(base, _)| base);

    match anchor {
        Some(anchor) => format!("{base}#{anchor}"),
        None => base.to_owned(),
    }
}

pub fn is_local(config: &Config, url: &str) -> bool {
    url.starts_with(&domain_paths::root_url(config)) && is_clean(url)
}

pub fn is_own(config: &Config, forums: &[Arc<Forum>], url: &str) -> bool {
    if is_local(config, url) {
        return true;
    }

    is_clean(url)
        && forums
            .iter()
            .filter_map(|forum| domain_paths::blog_url(config, forum))
            .any(|base| url.starts_with(&base))
}

fn is_clean(url: &str) -> bool {
    !url.chars().any(|c| c.is_control() || c == '\\')
}
