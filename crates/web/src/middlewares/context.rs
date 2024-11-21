use std::ops::Deref;
use std::sync::Arc;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use cf_core::config::Config;
use cf_domains::abilities::visible_forum;
use cf_domains::accounts::{ContextCount, SessionUser};
use cf_domains::forums::Forum;
use cf_domains::settings::Options;
use cf_domains::{AppState, accounts};
use tower_sessions::Session;

use crate::error::WebError;
use crate::middlewares::url_rewrite::OriginalPath;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UrlFlags {
    pub view_all: bool,
    pub show_read: bool,
}

impl UrlFlags {
    pub fn pairs(&self) -> Vec<(&'static str, &'static str)> {
        let mut pairs = Vec::with_capacity(2);

        if self.view_all {
            pairs.push(("view_all", "yes"));
        }

        if self.show_read {
            pairs.push(("srt", "yes"));
        }

        pairs
    }
}

pub fn url_flags(query: Option<&str>, signed_in: bool) -> UrlFlags {
    let params = serde_urlencoded::from_str::<Vec<(String, String)>>(query.unwrap_or_default()).unwrap_or_default();

    UrlFlags {
        view_all: params.iter().any(|(name, _)| name == "view_all"),
        show_read: signed_in && params.iter().any(|(name, _)| name == "srt"),
    }
}

#[derive(Clone, Debug)]
pub struct Inner {
    pub url_flags: UrlFlags,
    pub current_user: Option<Arc<SessionUser>>,
    pub current_forum: Option<Forum>,
    pub visible_forums: Vec<Forum>,
    pub settings: Arc<Options>,
    pub original_path: String,
    pub config: Config,
    pub flash: Option<String>,
    pub is_blog: bool,
    pub counts: ContextCount,
}

#[derive(Debug, Clone)]
pub struct Ctx(Arc<Inner>);

#[derive(Debug, Clone, Copy)]
pub struct Anonymous;

impl Deref for Ctx {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl Ctx {
    pub fn site_name(&self) -> &'static str {
        if self.is_blog {
            "SELFHTML Blog"
        } else {
            "SELFHTML Forum"
        }
    }

    pub fn title_infos(&self) -> &str {
        ""
    }

    pub fn forum_name(&self) -> &str {
        self.current_forum.as_ref().map_or("alle Foren", |f| f.name.as_str())
    }

    pub fn view_all(&self) -> bool {
        self.url_flags.view_all
    }

    pub fn is_admin(&self) -> bool {
        self.current_user.as_ref().is_some_and(|u| u.admin)
    }
}

pub async fn load(State(state): State<AppState>, session: Session, mut request: Request, next: Next) -> Response {
    let user_id: Option<i64> = session.get("user_id").await.unwrap_or(None);
    let current_user = if let Some(user_id) = user_id {
        state
            .users
            .entry(user_id)
            .or_optionally_insert_with(async {
                accounts::get_session_user(user_id, &state.pool)
                    .await
                    .unwrap_or(None)
                    .map(Arc::new)
            })
            .await
            .map(|v| v.into_value())
    } else {
        None
    };

    let current_user = match current_user {
        Some(user) => {
            let version: Option<i32> = session.get("session_version").await.unwrap_or(None);

            if version == Some(user.session_version) {
                Some(user)
            } else {
                let _ = session.flush().await;
                None
            }
        }

        None => None,
    };

    let current_forum = request.extensions().get::<Forum>().cloned();

    let forum_settings = state.settings(current_forum.as_ref().map(|f| f.forum_id));
    let settings = match current_user.as_ref().and_then(|user| user.settings.as_ref()) {
        Some(user_settings) => Arc::new(user_settings.or(&forum_settings)),
        None => forum_settings,
    };

    let permissions = current_user
        .as_ref()
        .map(|u| u.permissions.as_slice())
        .unwrap_or_default();

    let visible_forums = state
        .forums()
        .iter()
        .filter(|f| visible_forum(current_user.as_deref(), f, permissions))
        .cloned()
        .collect::<Vec<_>>();

    let counts = if let Some(current_user) = current_user.as_deref() {
        accounts::count_infos(current_user.user_id, &state.pool)
            .await
            .inspect_err(|e| tracing::error!(e = ?e, user_id = current_user.user_id, "could not count"))
            .ok()
    } else {
        None
    };

    let anonymous = current_user.is_none();

    let ctx = Ctx(Arc::new(Inner {
        url_flags: url_flags(request.uri().query(), !anonymous),
        flash: session.remove("flash").await.ok().flatten(),
        current_user,
        current_forum,
        visible_forums,
        config: state.config.clone(),
        settings,
        counts: counts.unwrap_or_default(),
        original_path: request
            .extensions()
            .get::<OriginalPath>()
            .map(|OriginalPath(s)| s.clone())
            .unwrap_or_default(),
        is_blog: request.uri().path().starts_with("/__blog"),
    }));

    request.extensions_mut().insert(ctx);

    let mut response = next.run(request).await;

    if anonymous {
        response.extensions_mut().insert(Anonymous);
    }

    response
}

impl<S: Send + Sync> FromRequestParts<S> for Ctx {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| WebError::Internal("request context missing".to_owned()))
    }
}
