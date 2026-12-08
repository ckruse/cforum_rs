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

use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;
use cf_domains::AppState;

use crate::csp::{self, ExternalFormAction, Geocoder, OwnAssets};

pub async fn set_headers(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;

    if !response.headers().contains_key(header::CONTENT_SECURITY_POLICY) {
        let extensions = response.extensions();
        let policy = csp::policy(
            &state,
            extensions.get::<OwnAssets>(),
            extensions.get::<Geocoder>().is_some(),
            extensions.get::<ExternalFormAction>().is_some(),
        );

        match HeaderValue::from_str(&policy) {
            Ok(value) => {
                response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, value);
            }

            Err(e) => tracing::error!(error = ?e, policy, "invalid content security policy"),
        }
    }

    let headers = response.headers_mut();

    // needed for CSRF; do not change to `no-referrer`!
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));

    response
}
