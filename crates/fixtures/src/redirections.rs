use sqlx::{Acquire, Postgres};

#[derive(Debug)]
pub struct RedirectionBuilder {
    path: Option<String>,
    destination: String,
    http_status: i32,
    comment: Option<String>,
}

impl Default for RedirectionBuilder {
    fn default() -> Self {
        Self {
            path: None,
            destination: "/".to_owned(),
            http_status: 301,
            comment: None,
        }
    }
}

impl RedirectionBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    pub fn destination(mut self, destination: impl Into<String>) -> Self {
        self.destination = destination.into();
        self
    }

    pub fn http_status(mut self, http_status: i32) -> Self {
        self.http_status = http_status;
        self
    }

    pub fn comment(mut self, comment: impl Into<String>) -> Self {
        self.comment = Some(comment.into());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> i64
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let path = self.path.unwrap_or_else(|| format!("/redirect-{}", super::next_id()));

        cf_query_builder::insert()
            .table("redirections")
            .set("path", path)
            .and_then(|q| q.set("destination", self.destination))
            .and_then(|q| q.set("http_status", self.http_status))
            .and_then(|q| q.set("comment", self.comment))
            .expect("failed to build redirection fixture")
            .returning("redirection_id")
            .into_query_scalar::<i64>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert redirection fixture")
    }
}
