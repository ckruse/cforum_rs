use axum::http::{HeaderMap, header};
use cf_core::config::Config;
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
    headers: &HeaderMap,
    return_to: Option<&str>,
    fallback: &str,
    anchor: Option<&str>,
) -> String {
    let referer = headers.get(header::REFERER).and_then(|value| value.to_str().ok());

    let url = [return_to, referer]
        .into_iter()
        .flatten()
        .find(|url| is_local(config, url))
        .unwrap_or(fallback);

    let base = url.split_once('#').map_or(url, |(base, _)| base);

    match anchor {
        Some(anchor) => format!("{base}#{anchor}"),
        None => base.to_owned(),
    }
}

fn is_local(config: &Config, url: &str) -> bool {
    url.starts_with(&domain_paths::root_url(config)) && !url.chars().any(|c| c.is_control() || c == '\\')
}
