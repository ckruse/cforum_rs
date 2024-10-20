use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, sqlx::Type)]
#[sqlx(type_name = "varchar", rename_all = "kebab-case")]
pub enum MessageFormat {
    Cforum,
    Html,
    Markdown,
    MarkdownBlog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Flag {
    OffTopic,
    NotConstructive,
    Illegal,
    Duplicate,
    Spam,
    Custom,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub struct Flags {
    #[serde(default)]
    pub mentions: Vec<(String, i64, bool)>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "cf_core::serde_tools::option_yes_no"
    )]
    pub no_answer_admin: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub no_answer: bool,
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub accepted: bool,
    pub flagged: Option<Flag>,
    #[serde(rename = "flagged_dup_url")]
    pub flagged_dup_url: Option<String>,
    pub reason: Option<String>,
    #[serde(rename = "custom_reason")]
    pub custom_reason: Option<String>,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Message {
    pub message_id: i64,
    pub thread_id: i64,
    pub forum_id: i64,
    pub parent_id: Option<i64>,
    pub user_id: Option<i64>,
    pub mid: Option<i64>,

    pub upvotes: i32,
    pub downvotes: i32,

    pub draft: bool,
    pub deleted: bool,
    pub format: MessageFormat,
    pub flags: sqlx::types::Json<Flags>,

    pub created_at: DateTime,
    pub updated_at: DateTime,

    pub author: String,
    pub uuid: Option<String>,
    pub ip: Option<String>,
    pub email: Option<String>,
    pub homepage: Option<String>,

    pub problematic_site: Option<String>,
    pub subject: String,
    pub content: String,

    pub editor_id: Option<i64>,
    pub edit_author: Option<String>,

    pub thumbnail: Option<String>,
    pub thumbnail_alt: Option<String>,
    pub excerpt: Option<String>,
}
