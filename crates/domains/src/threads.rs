use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};

use crate::settings::OpenClose;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub struct Flags {
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub no_archive: bool,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Thread {
    pub thread_id: i64,
    pub forum_id: i64,
    pub tid: Option<i64>,
    pub message_id: i64,

    pub slug: String,
    pub archived: bool,
    pub deleted: bool,
    pub sticky: bool,
    pub flags: sqlx::types::Json<Flags>,

    pub created_at: DateTime,
    pub updated_at: DateTime,
    pub latest_message: DateTime,

    #[sqlx(default)]
    pub open_state: Option<OpenClose>,
}
