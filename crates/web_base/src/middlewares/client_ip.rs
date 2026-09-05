use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::HeaderMap;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use cf_core::config::Config;
use cf_domains::AppState;

use crate::error::WebError;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug)]
pub struct ClientIp(pub IpAddr);

fn real_ip(headers: &HeaderMap) -> Option<IpAddr> {
    headers
        .get("x-real-ip")?
        .to_str()
        .ok()?
        .trim()
        .parse::<IpAddr>()
        .ok()
        .map(|ip| ip.to_canonical())
}

fn resolve(config: &Config, peer: IpAddr, headers: &HeaderMap) -> IpAddr {
    let peer = peer.to_canonical();

    if !config.trusted_proxies.contains(&peer) {
        return peer;
    }

    match real_ip(headers) {
        Some(ip) => ip,
        None => {
            tracing::warn!(%peer, "request from trusted proxy without valid X-Real-IP, falling back to peer address");
            peer
        }
    }
}

pub async fn extract(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip());

    match peer {
        Some(peer) => {
            let ip = resolve(&state.config, peer, request.headers());
            request.extensions_mut().insert(ClientIp(ip));
        }
        None => tracing::warn!("no peer address available, could not determine client IP"),
    }

    next.run(request).await
}

impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| WebError::Internal("client IP missing".to_owned()))
    }
}
