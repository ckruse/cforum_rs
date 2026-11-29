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
use axum::middleware::Next;
use axum::response::Response;
use cf_domains::AppState;
use cf_domains::accounts::{self, LAST_VISIT_UPDATE_INTERVAL, SessionUser};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::middlewares::context::Ctx;

pub async fn update(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let user = request
        .extensions()
        .get::<Ctx>()
        .and_then(|ctx| ctx.current_user.as_deref());

    if let Some(user) = user
        && needs_update(user)
    {
        tokio::spawn(reset_user(state, user.user_id));
    }

    next.run(request).await
}

fn needs_update(user: &SessionUser) -> bool {
    let now = Timestamp::now().to_zoned_datetime(TimeZone::UTC).datetime();

    user.last_visit
        .is_none_or(|ts| now.duration_since(ts.to_jiff()) >= LAST_VISIT_UPDATE_INTERVAL)
}

async fn reset_user(state: AppState, user_id: i64) {
    let last_visit = match accounts::reset_last_visit(user_id, &state.pool).await {
        Ok(Some(ts)) => ts,
        Ok(None) => return,

        Err(error) => {
            tracing::warn!(?error, user_id, "could not update last_visit");
            return;
        }
    };

    state.cache_last_visit(user_id, last_visit).await;
}
