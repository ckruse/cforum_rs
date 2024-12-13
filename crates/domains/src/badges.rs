use jiff_sqlx::DateTime;

#[derive(Debug, Clone, Copy, Eq, PartialEq, sqlx::Type)]
#[sqlx(type_name = "badge_medal_type_t", rename_all = "lowercase")]
pub enum BadgeMedalType {
    Bronze,
    Silver,
    Gold,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, sqlx::Type)]
#[sqlx(type_name = "varchar")]
pub enum BadgeType {
    #[sqlx(rename = "upvote")]
    Upvote,
    #[sqlx(rename = "downvote")]
    Downvote,
    #[sqlx(rename = "retag")]
    Retag,
    #[sqlx(rename = "create_tag")]
    CreateTag,
    #[sqlx(rename = "create_tag_synonym")]
    CreateTagSynonym,
    #[sqlx(rename = "edit_question")]
    EditQuestion,
    #[sqlx(rename = "edit_answer")]
    EditAnswer,
    #[sqlx(rename = "moderator_tools")]
    ModeratorTools,
    #[sqlx(rename = "seo_profi")]
    SeoProfi,
    #[sqlx(rename = "custom")]
    Custom,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Badge {
    pub badge_id: i32,
    pub score_needed: Option<i32>,
    pub name: String,
    pub description: Option<String>,
    pub slug: String,
    pub badge_medal_type: BadgeMedalType,
    pub badge_type: BadgeType,
    pub order: i32,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct BadgeUser {
    pub badge_user_id: i64,
    pub user_id: i64,
    pub badge_id: i64,
    pub active: bool,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}
