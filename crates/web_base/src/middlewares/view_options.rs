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

use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;

use crate::robots;
use crate::view_options::ViewOptions;

pub async fn load(mut request: Request, next: Next) -> Response {
    let options = ViewOptions::parse(request.uri().query(), request.headers());
    let noindex = options.has_view_query();

    request.extensions_mut().insert(options);
    let mut response = next.run(request).await;

    if noindex {
        response.headers_mut().extend(robots::NOINDEX);
    }

    response
}
