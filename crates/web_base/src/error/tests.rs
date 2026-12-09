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

use axum::response::IntoResponse;
use opentelemetry_sdk::trace::SpanData;
use pretty_assertions::assert_eq;

use super::WebError;
use crate::telemetry::tests::Capture;

fn exception_types(span: &SpanData) -> Vec<String> {
    span.events
        .iter()
        .filter(|event| event.name == "exception")
        .flat_map(|event| event.attributes.iter())
        .filter(|attribute| attribute.key.as_str() == "exception.type")
        .map(|attribute| attribute.value.as_str().into_owned())
        .collect()
}

#[test]
fn reports_only_server_errors_as_exceptions() {
    let capture = Capture::new();

    tracing::info_span!("internal").in_scope(|| WebError::Internal("connection lost".to_owned()).into_response());
    tracing::info_span!("not_found").in_scope(|| WebError::NotFound.into_response());

    assert_eq!(exception_types(&capture.span("internal")), vec!["WebError::Internal"]);
    assert_eq!(exception_types(&capture.span("not_found")), Vec::<String>::new());
}

#[test]
fn hides_internal_details_from_description() {
    let error = WebError::Core(cf_core::CoreError::General("secret detail".to_owned()));

    assert!(!error.description().contains("secret detail"));
    assert!(
        !WebError::Core(cf_core::CoreError::Forbidden)
            .description()
            .contains("core error")
    );
    assert_eq!(WebError::Locked.description(), WebError::Locked.to_string());
}
