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

use axum::Router;
use axum::body::Body;
use axum::http::header::{AsHeaderName, IntoHeaderName};
use axum::http::{HeaderMap, HeaderValue, Method, Request, Response, header};
use tower::ServiceExt;

#[derive(Debug)]
pub struct TestRequest {
    method: Method,
    uri: String,
    headers: HeaderMap,
    cookies: Vec<String>,
    body: Vec<u8>,
}

pub fn get(uri: &str) -> TestRequest {
    TestRequest::new(Method::GET, uri)
}

pub fn post(uri: &str) -> TestRequest {
    TestRequest::new(Method::POST, uri)
}

pub fn head(uri: &str) -> TestRequest {
    TestRequest::new(Method::HEAD, uri)
}

pub fn options(uri: &str) -> TestRequest {
    TestRequest::new(Method::OPTIONS, uri)
}

impl TestRequest {
    fn new(method: Method, uri: &str) -> Self {
        let mut headers = HeaderMap::new();
        // needed to pass the CSRF check
        headers.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));

        Self {
            method,
            uri: uri.to_owned(),
            headers,
            cookies: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn header(mut self, name: impl IntoHeaderName, value: &str) -> Self {
        self.headers
            .insert(name, HeaderValue::from_str(value).expect("invalid header value"));
        self
    }

    pub fn without_header(mut self, name: impl AsHeaderName) -> Self {
        self.headers.remove(name);
        self
    }

    pub fn cookie(mut self, cookie: impl Into<String>) -> Self {
        self.cookies.push(cookie.into());
        self
    }

    pub fn form(mut self, fields: &[(&str, &str)]) -> Self {
        self.body = serde_urlencoded::to_string(fields)
            .expect("form fields should be encodable")
            .into_bytes();
        self.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
    }

    pub fn json(mut self, value: &serde_json::Value) -> Self {
        self.body = value.to_string().into_bytes();
        self.header(header::CONTENT_TYPE, "application/json")
    }

    pub fn multipart(self, name: &str, filename: &str, content: &[u8]) -> Self {
        self.multipart_form(&[], &[(name, filename, content)])
    }

    pub fn multipart_form(mut self, fields: &[(&str, &str)], files: &[(&str, &str, &[u8])]) -> Self {
        const BOUNDARY: &str = "cf-test-boundary";

        let mut body = Vec::new();

        for (name, value) in fields {
            body.extend_from_slice(
                format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                    .as_bytes(),
            );
        }

        for (name, filename, content) in files {
            body.extend_from_slice(
                format!(
                    "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"; \
                     filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(content);
            body.extend_from_slice(b"\r\n");
        }

        body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());

        self.body = body;
        self.header(header::CONTENT_TYPE, &format!("multipart/form-data; boundary={BOUNDARY}"))
    }

    pub fn build(self) -> Request<Body> {
        let mut builder = Request::builder().method(self.method).uri(self.uri);

        for (name, value) in &self.headers {
            builder = builder.header(name, value);
        }

        if !self.cookies.is_empty() {
            builder = builder.header(header::COOKIE, self.cookies.join("; "));
        }

        builder.body(Body::from(self.body)).expect("invalid request")
    }

    pub async fn send(self, router: &Router) -> Response<Body> {
        router
            .clone()
            .oneshot(self.build())
            .await
            .expect("router is infallible")
    }
}
