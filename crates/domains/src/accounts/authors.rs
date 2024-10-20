use jiff_sqlx::DateTime;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Author {
    pub user_id: i64,
    pub username: String,
    pub admin: bool,
    pub active: bool,
    pub score: i32,
    pub avatar_file_name: Option<String>,
    pub avatar_updated_at: Option<DateTime>,
}

pub trait HasAvatar {
    fn user_id(&self) -> i64;
    fn avatar_file_name(&self) -> Option<&str>;
    fn avatar_updated_at(&self) -> Option<&DateTime>;
}

impl HasAvatar for Author {
    fn user_id(&self) -> i64 {
        self.user_id
    }

    fn avatar_file_name(&self) -> Option<&str> {
        self.avatar_file_name.as_deref()
    }

    fn avatar_updated_at(&self) -> Option<&DateTime> {
        self.avatar_updated_at.as_ref()
    }
}
