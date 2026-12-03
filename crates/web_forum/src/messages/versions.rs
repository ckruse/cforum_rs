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

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Redirect, Response};
use cf_domains::AppState;
use cf_domains::messages::{update, versions as message_versions};
use cf_web_base::message_targets::{DeleteVersionTarget, VersionsTarget};
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::robots;
use crate::views::message::versions::{StandView, stand_view};

#[derive(Template, WebTemplate)]
#[template(path = "messages/versions.html.j2")]
pub struct VersionsTpl {
    ctx: Ctx,
    title: String,
    message_url: String,
    stands: Vec<StandView>,
}

#[debug_handler(state = AppState)]
pub async fn versions(State(state): State<AppState>, target: VersionsTarget) -> Result<Response, WebError> {
    let message = target.message();
    let all = message_versions::stands(message, &update::versions(target.mid, &state.pool).await?);

    let compared = tokio::task::spawn_blocking(move || message_versions::compare(all))
        .await
        .map_err(|err| WebError::Internal(err.to_string()))?;

    let ctx = &target.ctx;
    let admin = ctx.actor().admin();

    let stands = compared
        .into_iter()
        .map(|compared| {
            let delete_url = match compared.stand.version_id {
                Some(id) if admin => Some(target.action_url(&format!("versions/{id}/delete"))),
                _ => None,
            };

            stand_view(ctx, compared, delete_url)
        })
        .collect();

    Ok((
        robots::NOINDEX,
        VersionsTpl {
            title: format!("Versions-Historie des Beitrags „{}“", message.subject),
            message_url: target.message_url(),
            stands,
            ctx: ctx.clone(),
        },
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
pub struct VersionParams {
    version_id: i64,
}

#[debug_handler(state = AppState)]
pub async fn delete_version(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    target: DeleteVersionTarget,
    Path(VersionParams { version_id }): Path<VersionParams>,
) -> Result<Response, WebError> {
    let version = update::get_version(target.mid, version_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let mut conn = state.pool.acquire().await?;
    update::delete_version(&version, user.user_id, &mut conn).await?;

    session.insert("flash", "Die Version wurde gelöscht.").await?;

    Ok(Redirect::to(&target.action_url("versions")).into_response())
}
