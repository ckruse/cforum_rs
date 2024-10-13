use cf_domains::settings::{Options, Settings};
use cf_query_builder::InsertStatement;
use sqlx::error::BoxDynError;
use sqlx::{Acquire, Postgres};

#[derive(Debug, Default)]
pub struct SettingsBuilder {
    forum_id: Option<i64>,
    user_id: Option<i64>,
    options: Option<Options>,
}

impl SettingsBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn forum_id(mut self, forum_id: i64) -> Self {
        self.forum_id = Some(forum_id);
        self
    }

    pub fn user_id(mut self, user_id: i64) -> Self {
        self.user_id = Some(user_id);
        self
    }

    pub fn options(mut self, options: Options) -> Self {
        self.options = Some(options);
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Settings
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        self.into_query()
            .expect("failed to build settings fixture")
            .into_query_as::<Settings>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert settings fixture")
    }

    fn into_query(self) -> Result<InsertStatement, BoxDynError> {
        let q = cf_query_builder::insert()
            .table("settings")
            .set("forum_id", self.forum_id)?
            .set("user_id", self.user_id)?
            .set("options", sqlx::types::Json(self.options.unwrap_or_default()))?
            .returning("*");

        Ok(q)
    }
}
