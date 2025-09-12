use axum::extract::multipart::MultipartError;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Json, debug_handler};
use cf_domains::cites::{self, CiteQuery, CiteVoteType};
use cf_domains::media::{self, UploadError};
use cf_domains::policies::{Policy, VoteCite};
use cf_domains::{AppState, accounts, profiles, tags};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::{ApiError, WebError};
use crate::middlewares::context::Ctx;
use crate::paths;
use crate::views::cites::vote_result;
use crate::views::{mails, message};

const MAX_SUGGESTIONS: i64 = 10;
const MAX_PREVIEW_BYTES: usize = 64 * 1024;

#[derive(Debug, Default, Deserialize)]
pub struct UsersParams {
    #[serde(default)]
    s: String,
    #[serde(default, rename = "match")]
    matching: profiles::NameMatch,
}

#[derive(Debug, Serialize)]
pub struct FoundUser {
    user_id: i64,
    username: String,
    avatar: Option<String>,
}

#[debug_handler]
pub async fn users(
    State(state): State<AppState>,
    ctx: Ctx,
    Query(params): Query<UsersParams>,
) -> Result<impl IntoResponse, ApiError> {
    let term = params.s.trim();

    let users = if term.is_empty() {
        Vec::new()
    } else {
        let except = ctx.user_id();
        profiles::suggest_users(term, params.matching, except, MAX_SUGGESTIONS, &state.pool).await?
    };

    let found = users
        .into_iter()
        .map(|user| FoundUser {
            avatar: paths::avatar_url(&ctx.config, Some(&user)),
            user_id: user.user_id,
            username: user.username,
        })
        .collect::<Vec<_>>();

    Ok(([(header::CACHE_CONTROL, "private, no-cache")], Json(found)))
}

#[debug_handler]
pub async fn tags(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let choices = tags::list_suggestions(&state.pool).await?;

    Ok(([(header::CACHE_CONTROL, "private, max-age=300")], Json(choices)))
}

#[derive(Debug, Deserialize)]
pub struct CiteVoteRequest {
    r#type: CiteVoteType,
}

#[debug_handler]
pub async fn vote_cite(
    State(state): State<AppState>,
    ctx: Ctx,
    Path(cite_id): Path<i64>,
    Json(request): Json<CiteVoteRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let user = ctx.current_user.clone().ok_or(WebError::Forbidden)?;
    let cite = cites::get_cite(cite_id, &state.pool).await?.ok_or(WebError::NotFound)?;

    VoteCite::new(ctx.actor(), &cite).check()?;

    let mut conn = state.pool.acquire().await?;
    cites::vote(cite.cite_id, user.user_id, request.r#type, &mut conn).await?;

    let cite = CiteQuery::new()
        .cite_id(cite_id)
        .with_votes(true)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    Ok(([(header::CACHE_CONTROL, "private, no-cache")], Json(vote_result(&ctx, &cite))))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreviewKind {
    Posting,
    Mail,
}

#[derive(Debug, Deserialize)]
pub struct PreviewRequest {
    content: String,
    kind: PreviewKind,
}

#[derive(Debug, Serialize)]
pub struct PreviewResponse {
    html: String,
}

#[debug_handler]
pub async fn preview(
    State(state): State<AppState>,
    ctx: Ctx,
    Json(request): Json<PreviewRequest>,
) -> Result<Response, ApiError> {
    if request.content.len() > MAX_PREVIEW_BYTES {
        return Ok(StatusCode::PAYLOAD_TOO_LARGE.into_response());
    }

    let html = match request.kind {
        PreviewKind::Posting => {
            let mentions = accounts::resolve_mentions(&request.content, &state.pool).await?;
            message::preview_html(&ctx, &request.content, &mentions)
        }

        PreviewKind::Mail => mails::body_html(&ctx, &request.content, "preview"),
    };

    Ok(([(header::CACHE_CONTROL, "private, no-cache")], Json(PreviewResponse { html })).into_response())
}

fn image_error(status: StatusCode, message: impl Into<String>) -> Response {
    let body = Json(json!({ "error": message.into() }));
    (status, [(header::CACHE_CONTROL, "private, no-cache")], body).into_response()
}

enum ReadError {
    TooLarge,
    Multipart(MultipartError),
}

async fn read_image(multipart: &mut Multipart, limit: usize) -> Result<Option<(Vec<u8>, Option<String>)>, ReadError> {
    while let Some(mut field) = multipart.next_field().await.map_err(ReadError::Multipart)? {
        if field.name() != Some("image") {
            continue;
        }

        let orig_name = field.file_name().map(str::to_owned);
        let mut bytes = Vec::new();

        while let Some(chunk) = field.chunk().await.map_err(ReadError::Multipart)? {
            if bytes.len() + chunk.len() > limit {
                return Err(ReadError::TooLarge);
            }

            bytes.extend_from_slice(&chunk);
        }

        return Ok(Some((bytes, orig_name)));
    }

    Ok(None)
}

#[debug_handler]
pub async fn upload_image(
    State(state): State<AppState>,
    ctx: Ctx,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let owner_id = ctx.user_id();

    if owner_id.is_none() && media::guest_limit_reached(&state.pool).await? {
        return Ok(image_error(
            StatusCode::TOO_MANY_REQUESTS,
            "Gerade wurden zu viele Bilder ohne Anmeldung hochgeladen. Bitte versuche es später noch einmal oder \
             melde dich an.",
        ));
    }

    let max_mb = media::max_filesize_mb(&ctx.settings);
    let limit = usize::try_from(max_mb * 1024 * 1024).unwrap_or(usize::MAX);

    let image = match read_image(&mut multipart, limit).await {
        Ok(image) => image,

        Err(ReadError::Multipart(error)) if error.status() != StatusCode::PAYLOAD_TOO_LARGE => {
            return Ok(image_error(
                error.status(),
                "Das Bild konnte nicht übertragen werden. Bitte versuche es noch einmal.",
            ));
        }

        Err(_) => {
            return Ok(image_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                format!("Das Bild ist zu groß (höchstens {max_mb} MB)."),
            ));
        }
    };

    let Some((bytes, orig_name)) = image.filter(|(bytes, _)| !bytes.is_empty()) else {
        return Ok(image_error(StatusCode::UNPROCESSABLE_ENTITY, "Bitte wähle ein Bild aus."));
    };

    let filename =
        match media::upload(&state.config.media_dir, &bytes, orig_name.as_deref(), owner_id, &state.pool).await {
            Ok(filename) => filename,

            Err(UploadError::Invalid(error)) => {
                return Ok(image_error(StatusCode::UNPROCESSABLE_ENTITY, error.to_string()));
            }

            Err(UploadError::Failed(error)) => return Err(error.into()),
        };

    let location = cf_domains::paths::image_url(&ctx.config, &filename);

    Ok(([(header::CACHE_CONTROL, "private, no-cache")], Json(json!({ "location": location }))).into_response())
}
