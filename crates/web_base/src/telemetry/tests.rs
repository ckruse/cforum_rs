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
use axum::http::Request;
use axum::middleware::from_fn;
use axum::routing::get;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider, SpanData};
use pretty_assertions::assert_eq;
use tower::ServiceExt;
use tower_http::trace::TraceLayer;
use tracing::subscriber::DefaultGuard;
use tracing_subscriber::layer::SubscriberExt;

use super::{make_span, on_response, record_route};

pub(crate) struct Capture {
    exporter: InMemorySpanExporter,
    _provider: SdkTracerProvider,
    _guard: DefaultGuard,
}

impl Capture {
    pub(crate) fn new() -> Self {
        let exporter = InMemorySpanExporter::default();
        let provider = SdkTracerProvider::builder()
            .with_simple_exporter(exporter.clone())
            .build();

        let subscriber =
            tracing_subscriber::registry().with(tracing_opentelemetry::layer().with_tracer(provider.tracer("test")));

        Self {
            exporter,
            _provider: provider,
            _guard: tracing::subscriber::set_default(subscriber),
        }
    }

    pub(crate) fn span(&self, name: &str) -> SpanData {
        self.exporter
            .get_finished_spans()
            .expect("finished spans")
            .into_iter()
            .find(|span| span.name == name)
            .expect("span not found")
    }
}

async fn ok() -> &'static str {
    "ok"
}

#[tokio::test]
async fn names_request_span_after_matched_route() {
    let capture = Capture::new();

    let app = Router::new()
        .route("/threads/{id}", get(ok))
        .route_layer(from_fn(record_route))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(make_span)
                .on_response(on_response),
        );

    let response = app
        .oneshot(Request::get("/threads/42").body(Body::empty()).unwrap())
        .await
        .unwrap();
    drop(response);

    let span = capture.span("GET /threads/{id}");
    let route = span
        .attributes
        .iter()
        .find(|attribute| attribute.key.as_str() == "http.route")
        .map(|attribute| attribute.value.as_str().into_owned());

    assert_eq!(route.as_deref(), Some("/threads/{id}"));
}
