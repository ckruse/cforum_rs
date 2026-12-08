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

use std::sync::Arc;

use axum::extract::{Query, Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use cf_domains::AppState;
use cf_domains::forums::Forum;
use serde::Deserialize;

use crate::error::WebError;
use crate::helpers;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone)]
pub struct OriginalPath(pub String);

#[derive(Debug, Clone)]
pub struct HostForum(pub Arc<Forum>);

const HOST_INDEPENDENT_PATHS: &[&str] = &["/ws", "/logout"];
const HOST_INDEPENDENT_PREFIXES: &[&str] = &["/api/", "/images/"];

pub async fn forum_slug(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    request.extensions_mut().insert(OriginalPath(path.clone()));

    if let Some(HostForum(forum)) = request.extensions().get::<HostForum>().cloned() {
        if !host_independent(&path)
            && let Err(response) = set_path(&mut request, &blog_path(&path))
        {
            return *response;
        }

        request.extensions_mut().insert(forum);
    } else {
        let forums = state.forums();
        let trimmed = path.trim_start_matches('/');
        let first = trimmed.split('/').next().unwrap_or("");
        let forum = forums.iter().find(|f| f.slug == first).cloned();

        if let Some(forum) = forum {
            if let Err(response) = set_path(&mut request, &format!("/all{}", &trimmed[first.len()..])) {
                return *response;
            }

            request.extensions_mut().insert(forum);
        }
    }

    next.run(request).await
}

fn host_independent(path: &str) -> bool {
    HOST_INDEPENDENT_PATHS.contains(&path) || HOST_INDEPENDENT_PREFIXES.iter().any(|prefix| path.starts_with(prefix))
}

fn blog_path(path: &str) -> String {
    match path {
        "/" => "/__blog".to_owned(),
        _ => format!("/__blog{path}"),
    }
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

pub async fn host_forum(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    if let Some(forum) = find_host_forum(&state.forums(), &request) {
        request.extensions_mut().insert(HostForum(forum));
    }

    next.run(request).await
}

fn find_host_forum(forums: &[Arc<Forum>], request: &Request) -> Option<Arc<Forum>> {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .or_else(|| request.uri().authority().map(|a| a.as_str()))?;

    forums
        .iter()
        .find(|forum| {
            forum
                .host
                .as_deref()
                .is_some_and(|forum_host| forum_host.eq_ignore_ascii_case(host))
        })
        .cloned()
}

#[derive(Debug, Deserialize)]
struct OldIds {
    t: i64,
    m: i64,
}

pub async fn trailing_slash(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let trimmed = path.trim_end_matches('/');

    if !matches!(*request.method(), Method::GET | Method::HEAD)
        || trimmed.len() == path.len()
        || trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with("/__")
    {
        return next.run(request).await;
    }

    let target = match request.uri().query() {
        Some(query) => format!("{trimmed}?{query}"),
        None => trimmed.to_owned(),
    };

    helpers::redirect(StatusCode::MOVED_PERMANENTLY, &target)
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
