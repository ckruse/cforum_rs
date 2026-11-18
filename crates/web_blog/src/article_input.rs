use axum::extract::{FromRequest, Request};
use cf_domains::articles::NewArticle;
use cf_domains::messages::Message;
use cf_domains::messages::create::NewMessage;
use cf_web_base::form::{FormRejection, MultipartForm};
use cf_web_base::message_input::{MessageInput, normalize_content};
use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ArticleFields {
    pub excerpt: String,
    #[serde(deserialize_with = "detrim::string")]
    pub thumbnail_alt: String,
    pub draft: bool,
    pub remove_thumbnail: bool,
}

impl ArticleFields {
    pub fn for_edit(message: &Message) -> Self {
        Self {
            excerpt: message.excerpt.clone().unwrap_or_default(),
            thumbnail_alt: message.thumbnail_alt.clone().unwrap_or_default(),
            draft: message.draft,
            remove_thumbnail: false,
        }
    }

    pub fn to_new_article(&self, message: NewMessage, thumbnail: Option<Vec<u8>>) -> NewArticle {
        NewArticle {
            message,
            excerpt: normalize_content(&self.excerpt),
            thumbnail_alt: self.thumbnail_alt.clone(),
            draft: self.draft,
            thumbnail,
            remove_thumbnail: self.remove_thumbnail,
            mentions: Vec::new(),
        }
    }
}

pub struct ArticleForm {
    pub message: MessageInput,
    pub article: ArticleFields,
    pub thumbnail: Option<Vec<u8>>,
}

impl<S> FromRequest<S> for ArticleForm
where
    S: Send + Sync,
{
    type Rejection = FormRejection;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let form = MultipartForm::from_request(req, state).await?;

        Ok(Self {
            message: form.data()?,
            article: form.data()?,
            thumbnail: form.file("thumbnail").map(|file| file.bytes.clone()),
        })
    }
}
