use std::ops::{Deref, DerefMut};

use axum::extract::rejection::RawFormRejection;
use axum::extract::{FromRequest, RawForm, Request};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use cf_core::text::normalize_newlines;
use serde::de::DeserializeOwned;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, Default)]
pub struct Form<T>(pub T);

impl<T> Deref for Form<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T> DerefMut for Form<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FormRejection {
    #[error(transparent)]
    Raw(#[from] RawFormRejection),

    #[error("Failed to deserialize form: {0}")]
    Query(serde_html_form::de::Error),

    #[error("Failed to deserialize form body: {0}")]
    Body(serde_html_form::de::Error),
}

impl IntoResponse for FormRejection {
    fn into_response(self) -> Response {
        match self {
            Self::Raw(rejection) => rejection.into_response(),
            Self::Query(_) => (StatusCode::BAD_REQUEST, self.to_string()).into_response(),
            Self::Body(_) => (StatusCode::UNPROCESSABLE_ENTITY, self.to_string()).into_response(),
        }
    }
}

impl<T, S> FromRequest<S> for Form<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = FormRejection;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let is_get_or_head = req.method() == Method::GET || req.method() == Method::HEAD;
        let RawForm(bytes) = RawForm::from_request(req, state).await?;

        parse(&bytes).map(Self).map_err(|error| {
            if is_get_or_head {
                FormRejection::Query(error)
            } else {
                FormRejection::Body(error)
            }
        })
    }
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_html_form::de::Error> {
    let mut serializer = form_urlencoded::Serializer::new(String::new());

    for (key, value) in form_urlencoded::parse(bytes) {
        serializer.append_pair(&key, &normalize_newlines(&value));
    }

    serde_html_form::from_str(&serializer.finish())
}
