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
    pub view_all_forum_ids: Vec<i64>,
    pub deleted: Deleted,
}

impl Visibility {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn view_all(&self) -> bool {
        !self.view_all_forum_ids.is_empty()
    }

    pub fn restrict_messages(&self, mut query: SelectStatement, alias: &str) -> Result<SelectStatement, CoreError> {
        let condition = self.message_condition(&mut query, alias)?;
        Ok(query.and_where(sql::assert_sql_safe(condition)))
    }

    pub fn deleted_condition(&self, query: &mut SelectStatement, alias: &str) -> Result<String, CoreError> {
        if !self.view_all() {
            return Ok(format!("NOT {alias}.deleted"));
        }

        let n = query.add_arg(self.view_all_forum_ids.clone())?;

        Ok(format!("({alias}.forum_id = ANY(${n}) OR NOT {alias}.deleted)"))
    }

    pub fn message_condition(&self, query: &mut SelectStatement, alias: &str) -> Result<String, CoreError> {
        let deleted = match self.deleted {
            Deleted::Hide => format!("NOT {alias}.deleted"),
            Deleted::ShowWithReason => {
                format!("(NOT {alias}.deleted OR NULLIF({alias}.flags->>'reason', '') IS NOT NULL)")
            }
        };

        let draft = match self.user_id {
            Some(user_id) => {
                let n = query.add_arg(user_id)?;
                format!("(NOT {alias}.draft OR {alias}.user_id = ${n})")
            }

            None => format!("NOT {alias}.draft"),
        };

        if !self.view_all() {
            return Ok(format!("{deleted} AND {draft}"));
        }

        let n = query.add_arg(self.view_all_forum_ids.clone())?;

        Ok(format!("({alias}.forum_id = ANY(${n}) OR ({deleted} AND {draft}))"))
    }
}
