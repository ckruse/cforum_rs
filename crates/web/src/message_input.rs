use cf_domains::messages::composition;
use cf_domains::threads::create::NewThread;
use serde::Deserialize;
use tower_cookies::Cookies;

use crate::identity::{AUTHOR_COOKIE, EMAIL_COOKIE, HOMEPAGE_COOKIE};
use crate::middlewares::context::Ctx;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct MessageInput {
    #[serde(deserialize_with = "detrim::string")]
    pub subject: String,
    #[serde(deserialize_with = "detrim::string")]
    pub author: String,
    #[serde(deserialize_with = "detrim::string")]
    pub email: String,
    #[serde(deserialize_with = "detrim::string")]
    pub homepage: String,
    #[serde(deserialize_with = "detrim::string")]
    pub problematic_site: String,
    pub content: String,
    pub tags: Vec<String>,
    #[serde(deserialize_with = "cf_core::serde_tools::option_string_number::deserialize")]
    pub forum_id: Option<i64>,
    pub save_identity: bool,
    #[serde(with = "cf_core::serde_tools::yes_no")]
    pub preview: bool,
    pub website: String,
}

impl MessageInput {
    pub fn from_env(ctx: &Ctx, cookies: &Cookies) -> Self {
        Self {
            author: author(ctx, cookies),
            email: ctx
                .settings
                .email
                .clone()
                .or_else(|| cookie_value(cookies, EMAIL_COOKIE))
                .unwrap_or_default(),
            homepage: ctx
                .settings
                .url
                .clone()
                .or_else(|| cookie_value(cookies, HOMEPAGE_COOKIE))
                .unwrap_or_default(),
            content: composition::compose(&ctx.settings, None, ""),
            ..Default::default()
        }
    }

    pub fn tag_inputs(&self, max_tags: usize) -> Vec<(usize, String)> {
        (0..max_tags.max(self.tags.len()))
            .map(|i| (i + 1, self.tags.get(i).cloned().unwrap_or_default()))
            .collect()
    }

    pub fn to_new_thread(&self, ctx: &Ctx, uuid: Option<String>) -> NewThread {
        let author = match ctx.current_user.as_deref() {
            Some(user) => user.username.clone(),
            None => self.author.clone(),
        };

        NewThread {
            subject: self.subject.clone(),
            author,
            email: self.email.clone(),
            homepage: self.homepage.clone(),
            problematic_site: self.problematic_site.clone(),
            content: normalize_content(&self.content),
            tags: normalize_tags(&self.tags),
            user_id: ctx.current_user.as_deref().map(|user| user.user_id),
            uuid,
        }
    }
}

fn normalize_content(content: &str) -> String {
    let content = content.replace("\r\n", "\n").replace('\r', "\n");
    let content = content.trim_end();

    let start = match content.find(|c: char| !c.is_whitespace()) {
        Some(first) => content[..first].rfind('\n').map_or(0, |newline| newline + 1),
        None => content.len(),
    };

    content[start..].to_owned()
}

fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut normalized: Vec<String> = Vec::with_capacity(tags.len());

    for tag in tags {
        let tag = tag.trim().to_lowercase();

        if !tag.is_empty() && !normalized.contains(&tag) {
            normalized.push(tag);
        }
    }

    normalized
}

fn author(ctx: &Ctx, cookies: &Cookies) -> String {
    match ctx.current_user.as_deref() {
        Some(user) => user.username.clone(),
        None => cookie_value(cookies, AUTHOR_COOKIE).unwrap_or_default(),
    }
}

fn cookie_value(cookies: &Cookies, name: &str) -> Option<String> {
    let cookie = cookies.get(name)?;
    let value = cookie.value().trim();

    if value.is_empty() { None } else { Some(value.to_owned()) }
}
