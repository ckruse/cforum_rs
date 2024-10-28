use cf_core::CoreError;
use cf_query_builder::{self as sql, SelectStatement};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Deleted {
    #[default]
    Hide,
    ShowWithReason,
}

#[derive(Debug, Clone, Default)]
pub struct Visibility {
    pub forum_ids: Vec<i64>,
    pub user_id: Option<i64>,
    pub view_all: bool,
    pub deleted: Deleted,
}

impl Visibility {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn restrict_messages(&self, query: SelectStatement, alias: &str) -> Result<SelectStatement, CoreError> {
        if self.view_all {
            return Ok(query);
        }

        let query = match self.deleted {
            Deleted::Hide => query.and_where(sql::assert_sql_safe(format!("NOT {alias}.deleted"))),
            Deleted::ShowWithReason => query.and_where(sql::assert_sql_safe(format!(
                "NOT {alias}.deleted OR NULLIF({alias}.flags->>'reason', '') IS NOT NULL"
            ))),
        };

        let query = match self.user_id {
            Some(user_id) => query.and_where_with_args(
                sql::assert_sql_safe(format!("NOT {alias}.draft OR {alias}.user_id = $n")),
                vec![user_id],
            )?,
            None => query.and_where(sql::assert_sql_safe(format!("NOT {alias}.draft"))),
        };

        Ok(query)
    }
}
