use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Redirect, Response};
use cf_domains::AppState;
use cf_domains::messages::{update, versions as message_versions};
use serde::Deserialize;
use tower_sessions::Session;

use super::utils::{DeleteVersionTarget, VersionsTarget};
use crate::error::WebError;
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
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

    Ok(VersionsTpl {
        title: format!("Versions-Historie des Beitrags „{}“", message.subject),
        message_url: target.message_url(),
        stands,
        ctx: ctx.clone(),
    }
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
