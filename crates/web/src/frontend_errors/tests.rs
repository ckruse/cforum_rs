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
use axum::http::StatusCode;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{route, upstream_url};

#[test]
fn upstream_url_uses_server_key() {
    assert_eq!(
        upstream_url("server-key", Some("1.2.3")).as_str(),
        "https://appsignal-endpoint.net/collect?api_key=server-key&version=1.2.3"
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn cross_origin_reports_are_rejected(pool: PgPool) {
    let state = cf_fixtures::app_state(pool).await;
    let router = Router::new().route("/__errors", route(&state, "server-key").unwrap());

    let response = cf_fixtures::post("/__errors")
        .header("sec-fetch-site", "cross-site")
        .send(&router)
        .await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}
