use cf_domains::groups::{Group, GroupUser, Permission, PermissionType};
use sqlx::{Acquire, Postgres};

#[derive(Debug, Default)]
pub struct GroupBuilder {
    name: Option<String>,
}

impl GroupBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Group
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let now = super::now();

        cf_query_builder::insert()
            .table("groups")
            .set("name", self.name.unwrap_or_else(|| format!("group-{}", super::next_id())))
            .and_then(|q| q.set("created_at", now))
            .and_then(|q| q.set("updated_at", now))
            .expect("failed to build group fixture")
            .returning("*")
            .into_query_as::<Group>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert group fixture")
    }
}

#[derive(Debug)]
pub struct GroupUserBuilder {
    group_id: i64,
    user_id: i64,
}

impl GroupUserBuilder {
    pub fn new(group_id: i64, user_id: i64) -> Self {
        Self { group_id, user_id }
    }

    pub async fn create<'a, A>(self, db: A) -> GroupUser
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        cf_query_builder::insert()
            .table("groups_users")
            .set("group_id", self.group_id)
            .and_then(|q| q.set("user_id", self.user_id))
            .expect("failed to build group user fixture")
            .returning("*")
            .into_query_as::<GroupUser>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert group user fixture")
    }
}

#[derive(Debug)]
pub struct PermissionBuilder {
    group_id: i64,
    forum_id: i64,
    permission: PermissionType,
}

impl PermissionBuilder {
    pub fn new(group_id: i64, forum_id: i64, permission: PermissionType) -> Self {
        Self {
            group_id,
            forum_id,
            permission,
        }
    }

    pub async fn create<'a, A>(self, db: A) -> Permission
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        cf_query_builder::insert()
            .table("forums_groups_permissions")
            .set("group_id", self.group_id)
            .and_then(|q| q.set("forum_id", self.forum_id))
            .and_then(|q| q.set("permission", self.permission))
            .expect("failed to build permission fixture")
            .returning("*")
            .into_query_as::<Permission>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert permission fixture")
    }
}
