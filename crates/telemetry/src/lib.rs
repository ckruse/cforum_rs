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

use std::backtrace::Backtrace;
use std::panic::PanicHookInfo;
use std::sync::OnceLock;

use anyhow::Context;
use opentelemetry::KeyValue;
use opentelemetry::trace::{Status, TraceContextExt as _, TracerProvider as _};
use opentelemetry_otlp::SpanExporter;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing_opentelemetry::OpenTelemetrySpanExt;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const SERVICE_NAME: &str = "cforum";

pub struct Telemetry {
    provider: Option<SdkTracerProvider>,
}

impl Telemetry {
    pub fn shutdown(self) {
        if let Some(provider) = self.provider
            && let Err(error) = provider.shutdown()
        {
            tracing::warn!(%error, "telemetry: shutdown failed");
        }
    }
}

pub fn init() -> anyhow::Result<Telemetry> {
    let provider = if std::env::var_os("OTEL_EXPORTER_OTLP_ENDPOINT").is_some() {
        Some(tracer_provider()?)
    } else {
        None
    };

    let otel = provider
        .as_ref()
        .map(|provider| tracing_opentelemetry::layer().with_tracer(provider.tracer(SERVICE_NAME)));

    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with(tracing_subscriber::fmt::layer())
        .with(otel)
        .try_init()?;

    std::panic::set_hook(Box::new(report_panic));

    Ok(Telemetry { provider })
}

pub fn revision() -> &'static str {
    static REVISION: OnceLock<String> = OnceLock::new();

    REVISION
        .get_or_init(|| std::env::var("APPSIGNAL_REVISION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_owned()))
}

pub fn record_error(kind: &str, message: &str) {
    record_exception(kind, message, None);
}

pub fn rename_span(span: &tracing::Span, name: String) {
    span.context().span().update_name(name);
}

fn record_exception(kind: &str, message: &str, stacktrace: Option<String>) {
    let mut attributes = vec![
        KeyValue::new("exception.type", kind.to_owned()),
        KeyValue::new("exception.message", message.to_owned()),
    ];

    if let Some(stacktrace) = stacktrace {
        attributes.push(KeyValue::new("exception.stacktrace", stacktrace));
    }

    let span = tracing::Span::current();
    span.add_event("exception", attributes);
    span.set_status(Status::error(message.to_owned()));
}

fn report_panic(info: &PanicHookInfo<'_>) {
    let message = info.to_string();
    let backtrace = Backtrace::force_capture().to_string();

    tracing::error!(error.kind = "panic", %backtrace, "{message}");
    record_exception("panic", &message, Some(backtrace));
}

fn tracer_provider() -> anyhow::Result<SdkTracerProvider> {
    let exporter = SpanExporter::builder().with_http().build()?;

    let resource = Resource::builder()
        .with_service_name(SERVICE_NAME)
        .with_attributes([
            KeyValue::new("host.name", host_name()),
            KeyValue::new("appsignal.config.name", env_or("APPSIGNAL_APP_NAME", "cforum")),
            KeyValue::new("appsignal.config.environment", env_or("APPSIGNAL_APP_ENV", "development")),
            KeyValue::new(
                "appsignal.config.push_api_key",
                std::env::var("APPSIGNAL_PUSH_API_KEY").context("APPSIGNAL_PUSH_API_KEY is not set")?,
            ),
            KeyValue::new("appsignal.config.revision", revision().to_owned()),
            KeyValue::new("appsignal.config.language_integration", "rust"),
        ])
        .build();

    Ok(SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(resource)
        .build())
}

fn host_name() -> String {
    match hostname::get() {
        Ok(name) => name.to_string_lossy().into_owned(),
        Err(_) => "unknown".to_owned(),
    }
}

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_owned())
}
