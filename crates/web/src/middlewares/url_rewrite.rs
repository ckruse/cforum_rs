use axum::extract::{Query, Request, State};
use axum::http::header;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use cf_domains::AppState;
use cf_domains::forums::ForumType;
use serde::Deserialize;

use crate::error::WebError;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone)]
pub struct OriginalPath(pub String);

pub async fn forum_slug(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    request.extensions_mut().insert(OriginalPath(path.clone()));

    let forums = state.forums();

    if is_blog_host(&state, &request) {
        let forum = forums.iter().find(|f| f.r#type == ForumType::Blog).cloned();

        if let Some(forum) = forum {
            if let Err(response) = set_path(&mut request, &format!("/__blog{}", path)) {
                return *response;
            }

            request.extensions_mut().insert(forum);
        }
    } else {
        let first = path.trim_start_matches('/').split('/').next().unwrap_or("");
        let forum = forums.iter().find(|f| f.slug == first).cloned();

        if let Some(forum) = forum {
            if let Err(response) = set_path(&mut request, &format!("/all{}", &path[first.len() + 1..])) {
                return *response;
            }

            request.extensions_mut().insert(forum);
        }
    }

    next.run(request).await
}

fn set_path(request: &mut Request, path: &str) -> Result<(), Box<Response>> {
    let mut uri = request.uri().clone().into_parts();
    let rewritten = format!("{path}{}", request.uri().query().map(|q| format!("?{q}")).unwrap_or_default());
    uri.path_and_query = rewritten.parse().ok();

    match axum::http::Uri::from_parts(uri) {
        Ok(uri) => {
            *request.uri_mut() = uri;
            Ok(())
        }

        Err(e) => Err(Box::new(WebError::Internal(e.to_string()).into_response())),
    }
}

pub(crate) fn is_blog_host(state: &AppState, request: &Request) -> bool {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .or_else(|| request.uri().authority().map(|a| a.as_str()));

    match (host, state.config.blog_hostname()) {
        (Some(host), Some(blog)) => host.eq_ignore_ascii_case(blog),
        _ => false,
    }
}

#[derive(Debug, Deserialize)]
struct OldIds {
    t: i64,
    m: i64,
}

pub async fn legacy(mut request: Request, next: Next) -> Response {
    let path = request.uri().path();

    let rewritten = if let Some(id) = path
        .strip_prefix("/m")
        .filter(|id| id.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|id| id.parse::<i64>().ok())
    {
        Some(format!("/__rewrite/m/{id}"))
    } else if matches!(path, "/" | "/my" | "/my/") {
        Query::<OldIds>::try_from_uri(request.uri())
            .ok()
            .map(|Query(ids)| format!("/__rewrite/t/{}/m/{}", ids.t, ids.m))
    } else {
        None
    };

    if let Some(rewritten) = rewritten
        && let Err(response) = set_path(&mut request, &rewritten)
    {
        return *response;
    }

    next.run(request).await
}
