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

use std::ops::{Deref, DerefMut};

use axum::extract::multipart::{MultipartError, MultipartRejection};
use axum::extract::rejection::RawFormRejection;
use axum::extract::{FromRequest, Multipart, RawForm, Request};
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

    #[error(transparent)]
    Multipart(#[from] MultipartRejection),

    #[error(transparent)]
    MultipartField(#[from] MultipartError),
}

impl IntoResponse for FormRejection {
    fn into_response(self) -> Response {
        match self {
            Self::Raw(rejection) => rejection.into_response(),
            Self::Query(_) => (StatusCode::BAD_REQUEST, self.to_string()).into_response(),
            Self::Body(_) => (StatusCode::UNPROCESSABLE_ENTITY, self.to_string()).into_response(),
            Self::Multipart(rejection) => rejection.into_response(),
            Self::MultipartField(error) => error.into_response(),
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

#[derive(Debug, Clone)]
pub struct Upload {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct MultipartForm {
    fields: Vec<(String, String)>,
    files: Vec<Upload>,
}

impl MultipartForm {
    pub fn data<T: DeserializeOwned>(&self) -> Result<T, FormRejection> {
        from_pairs(self.fields.iter().map(|(key, value)| (key.as_str(), value.as_str()))).map_err(FormRejection::Body)
    }

    pub fn file(&self, name: &str) -> Option<&Upload> {
        self.files.iter().find(|file| file.name == name)
    }
}

impl<S> FromRequest<S> for MultipartForm
where
    S: Send + Sync,
{
    type Rejection = FormRejection;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let mut multipart = Multipart::from_request(req, state).await?;
        let mut fields = Vec::new();
        let mut files = Vec::new();

        while let Some(field) = multipart.next_field().await? {
            let name = field.name().unwrap_or_default().to_owned();

            if field.file_name().is_some() {
                let bytes = field.bytes().await?;

                if !bytes.is_empty() {
                    files.push(Upload {
                        name,
                        bytes: bytes.to_vec(),
                    });
                }
            } else {
                fields.push((name, field.text().await?));
            }
        }

        Ok(Self { fields, files })
    }
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_html_form::de::Error> {
    from_pairs(form_urlencoded::parse(bytes))
}

fn from_pairs<T, K, V>(pairs: impl IntoIterator<Item = (K, V)>) -> Result<T, serde_html_form::de::Error>
where
    T: DeserializeOwned,
    K: AsRef<str>,
    V: AsRef<str>,
{
    let mut serializer = form_urlencoded::Serializer::new(String::new());

    for (key, value) in pairs {
        serializer.append_pair(key.as_ref(), &normalize_newlines(value.as_ref()));
    }

    serde_html_form::from_str(&serializer.finish())
}
