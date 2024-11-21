use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;
use cf_core::config::Config;
use cf_domains::AppState;
use tower_cookies::Cookie;

use crate::middlewares::context::Anonymous;
use crate::middlewares::remember_me::build_named_cookie;
use crate::view_options::{ORDER_COOKIE, READMODE_COOKIE, ViewOptions, cookie, order_str, readmode_str};

const COOKIE_DAYS: i64 = 360;

pub async fn load(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    let options = ViewOptions::parse(request.uri().query(), request.headers());
    let cookies = pending_cookies(&options, request.headers(), &state.config);

    request.extensions_mut().insert(options);
    let mut response = next.run(request).await;

    if response.extensions().get::<Anonymous>().is_none() {
        return response;
    }

    for cookie in cookies {
        match HeaderValue::from_str(&cookie.to_string()) {
            Ok(value) => {
                response.headers_mut().append(header::SET_COOKIE, value);
            }

            Err(e) => tracing::warn!(error = ?e, name = cookie.name(), "could not set view option cookie"),
        }
    }

    response
}

fn pending_cookies(options: &ViewOptions, headers: &HeaderMap, config: &Config) -> Vec<Cookie<'static>> {
    let wanted = [
        (ORDER_COOKIE, options.order_from_query().map(order_str)),
        (READMODE_COOKIE, options.readmode_from_query().map(readmode_str)),
    ];

    wanted
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
        .filter(|(name, value)| cookie(headers, name) != Some(*value))
        .map(|(name, value)| build_named_cookie(name, value.to_owned(), config, COOKIE_DAYS))
        .collect()
}
