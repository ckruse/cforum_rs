/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

use sqlx::error::BoxDynError;
use sqlx::postgres::PgArguments;
use sqlx::{SqlSafeStr, SqlStr};

use crate::{Condition, HasArgs, JunctionType, LimitValue, assert_sql_safe, push_where_clause, sql_string};

#[derive(Clone, Copy, Debug)]
pub enum LockMode {
    Update,
    NoKeyUpdate,
    Share,
    KeyShare,
}

#[derive(Default, Debug)]
pub struct Cte {
    pub name: String,
    pub statement: String,
    pub recursive: bool,
}

#[derive(Default, Debug)]
pub struct SelectStatement {
    pub distinct_on: Vec<String>,
    pub fields: Vec<String>,
    pub table: String,

    pub joins: Vec<String>,
    pub ctes: Vec<Cte>,

    pub conditions: Vec<Condition>,
    pub args: PgArguments,
    pub args_count: usize,

    pub order_by: Vec<String>,
    pub limit: Option<String>,
    pub offset: Option<String>,

    pub group_by: Vec<String>,
    pub having: Option<String>,

    pub lock: Option<LockMode>,
    pub no_wait: bool,
    pub skip_locked: bool,
}

impl HasArgs for SelectStatement {
    fn args_mut(&mut self) -> (&mut PgArguments, &mut usize) {
        (&mut self.args, &mut self.args_count)
    }
}

impl SelectStatement {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_arg<'q, T>(&mut self, arg: T) -> Result<usize, BoxDynError>
    where
        T: sqlx::encode::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send,
    {
        HasArgs::add_arg(self, arg)
    }

    pub fn distinct_on(mut self, field: impl SqlSafeStr) -> Self {
        self.distinct_on.push(sql_string(field));
        self
    }

    pub fn select(mut self, field: impl SqlSafeStr) -> Self {
        self.fields.push(sql_string(field));
        self
    }

    pub fn select_with_args<'q, T>(mut self, field: impl SqlSafeStr, args: Vec<T>) -> Result<Self, BoxDynError>
    where
        T: sqlx::encode::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send,
    {
        let field = self.bind_placeholders(field, args)?;

        self.fields.push(field);
        Ok(self)
    }

    pub fn from(mut self, table: impl SqlSafeStr) -> Self {
        self.table = sql_string(table);
        self
    }

    pub fn left_join(mut self, table: impl SqlSafeStr, on: impl SqlSafeStr) -> Self {
        let (table, on) = (sql_string(table), sql_string(on));

        self.joins.push(format!("LEFT JOIN {table} ON {on}"));
        self
    }

    pub fn join_with_args<'q, T>(
        mut self,
        join_type: impl SqlSafeStr,
        table: impl SqlSafeStr,
        on: impl SqlSafeStr,
        args: Vec<T>,
    ) -> Result<Self, BoxDynError>
    where
        T: sqlx::encode::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send,
    {
        let join_type = sql_string(join_type);
        let table = sql_string(table);
        let on = self.bind_placeholders(on, args)?;

        self.joins.push(format!("{join_type} {table} ON {on}"));
        Ok(self)
    }

    pub fn inner_join(mut self, table: impl SqlSafeStr, on: impl SqlSafeStr) -> Self {
        let (table, on) = (sql_string(table), sql_string(on));

        self.joins.push(format!("INNER JOIN {table} ON {on}"));
        self
    }

    pub fn with_cte(mut self, name: impl SqlSafeStr, statement: SelectStatement) -> Result<Self, BoxDynError> {
        if self.args_count != 0 {
            return Err("cannot use with_cte when args are already set".into());
        }

        self.ctes.push(Cte {
            name: sql_string(name),
            statement: statement.build_string(),
            recursive: false,
        });

        self.args = statement.args;
        self.args_count = statement.args_count;

        Ok(self)
    }

    pub fn with_recursive_cte(
        mut self,
        name: impl SqlSafeStr,
        statement: SelectStatement,
    ) -> Result<Self, BoxDynError> {
        if self.args_count != 0 {
            return Err("cannot use with_cte when args are already set".into());
        }

        self.ctes.push(Cte {
            name: sql_string(name),
            statement: statement.build_string(),
            recursive: true,
        });

        self.args = statement.args;
        self.args_count = statement.args_count;

        Ok(self)
    }

    pub fn cross_join_lateral(
        mut self,
        statement: SelectStatement,
        alias: impl SqlSafeStr,
    ) -> Result<Self, BoxDynError> {
        if self.args_count != 0 {
            return Err("cannot use cross_join_lateral when args are already set".into());
        }

        let alias = sql_string(alias);
        self.joins
            .push(format!("CROSS JOIN LATERAL ({}) {alias}", statement.build_string()));

        self.args = statement.args;
        self.args_count = statement.args_count;

        Ok(self)
    }

    pub fn and_where(self, cond: impl SqlSafeStr) -> Self {
        self.where_clause(JunctionType::And, cond)
    }

    pub fn or_where(self, cond: impl SqlSafeStr) -> Self {
        self.where_clause(JunctionType::Or, cond)
    }

    pub fn and_where_with_args<'q, T>(self, cond: impl SqlSafeStr, args: Vec<T>) -> Result<Self, BoxDynError>
    where
        T: sqlx::encode::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send,
    {
        self.where_clause_with_args(JunctionType::And, cond, args)
    }

    pub fn or_where_with_args<'q, T>(self, cond: impl SqlSafeStr, args: Vec<T>) -> Result<Self, BoxDynError>
    where
        T: sqlx::encode::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send,
    {
        self.where_clause_with_args(JunctionType::Or, cond, args)
    }

    pub fn where_clause(mut self, junction: JunctionType, cond: impl SqlSafeStr) -> Self {
        self.conditions.push(Condition {
            junction,
            condition: sql_string(cond),
        });
        self
    }

    pub fn where_clause_with_args<'q, T>(
        mut self,
        junction: JunctionType,
        cond: impl SqlSafeStr,
        args: Vec<T>,
    ) -> Result<Self, BoxDynError>
    where
        T: sqlx::encode::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send,
    {
        let cond = self.bind_placeholders(cond, args)?;

        self.conditions.push(Condition {
            junction,
            condition: cond,
        });

        Ok(self)
    }

    pub fn order_by(mut self, field: impl SqlSafeStr) -> Self {
        self.order_by.push(sql_string(field));
        self
    }

    pub fn order_by_with_args<'q, T>(mut self, field: impl SqlSafeStr, args: Vec<T>) -> Result<Self, BoxDynError>
    where
        T: sqlx::encode::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send,
    {
        let field_str = self.bind_placeholders(field, args)?;

        self.order_by.push(field_str);
        Ok(self)
    }

    pub fn limit(mut self, limit: impl LimitValue) -> Self {
        self.limit = Some(limit.render());
        self
    }

    pub fn offset(mut self, offset: impl LimitValue) -> Self {
        self.offset = Some(offset.render());
        self
    }

    pub fn group_by(mut self, field: impl SqlSafeStr) -> Self {
        self.group_by.push(sql_string(field));
        self
    }

    pub fn having(mut self, cond: impl SqlSafeStr) -> Self {
        self.having = Some(sql_string(cond));
        self
    }

    pub fn lock(mut self, lock: LockMode) -> Self {
        self.lock = Some(lock);
        self
    }

    pub fn no_wait(mut self) -> Self {
        self.no_wait = true;
        self
    }

    pub fn skip_locked(mut self) -> Self {
        self.skip_locked = true;
        self
    }

    pub fn build(&self) -> SqlStr {
        assert_sql_safe(self.build_string())
    }

    pub(crate) fn build_string(&self) -> String {
        let mut str = "".to_string();

        if !self.ctes.is_empty() {
            str.push_str("WITH ");

            for (i, cte) in self.ctes.iter().enumerate() {
                if i > 0 {
                    str.push_str(", ");
                }

                if cte.recursive {
                    str.push_str("RECURSIVE ");
                }

                str.push_str(&cte.name);
                str.push_str(" AS (");

                str.push_str(&cte.statement);
                str.push(')');
            }
            str.push(' ');
        }

        str.push_str("SELECT ");

        if !self.distinct_on.is_empty() {
            str.push_str("DISTINCT ON (");
            str.push_str(&self.distinct_on.join(", "));
            str.push_str(") ");
        }

        if self.fields.is_empty() {
            str.push('*');
        } else {
            str.push_str(&self.fields.join(", "));
        }

        str.push_str(" FROM ");
        str.push_str(&self.table);

        if !self.joins.is_empty() {
            str.push(' ');
            str.push_str(&self.joins.join(" "));
        }

        push_where_clause(&mut str, &self.conditions);

        if !self.group_by.is_empty() {
            str.push_str(" GROUP BY ");

            for (i, group_by) in self.group_by.iter().enumerate() {
                if i != 0 {
                    str.push_str(", ");
                }
                str.push_str(group_by);
            }
        }

        if let Some(having) = &self.having {
            str.push_str(" HAVING (");
            str.push_str(having);
            str.push(')');
        }

        if !self.order_by.is_empty() {
            str.push_str(" ORDER BY ");

            for (i, field) in self.order_by.iter().enumerate() {
                if i != 0 {
                    str.push_str(", ");
                }
                str.push_str(field);
            }
        }

        if let Some(limit) = &self.limit {
            str.push_str(" LIMIT ");
            str.push_str(limit);
        }

        if let Some(offset) = &self.offset {
            str.push_str(" OFFSET ");
            str.push_str(offset);
        }

        if let Some(lock) = self.lock {
            str.push_str(" FOR ");
            match lock {
                LockMode::Update => str.push_str("UPDATE"),
                LockMode::NoKeyUpdate => str.push_str("NO KEY UPDATE"),
                LockMode::Share => str.push_str("SHARE"),
                LockMode::KeyShare => str.push_str("KEY SHARE"),
            }
        }

        if self.skip_locked {
            str.push_str(" SKIP LOCKED");
        } else if self.no_wait {
            str.push_str(" NOWAIT");
        }

        str
    }
}

#[cfg(test)]
mod test {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::{and_where, join, or_where, order_by, select};

    #[test]
    fn basic_select() {
        let stmt = SelectStatement::new().select("id").select("name").from("users");
        assert_eq!(stmt.build().as_str(), "SELECT id, name FROM users");
    }

    #[test]
    fn select_with_distinct_on() {
        let stmt = SelectStatement::new()
            .distinct_on("agent_id")
            .select("id")
            .from("status_protocol")
            .order_by("agent_id, started_at DESC");

        assert_eq!(
            stmt.build().as_str(),
            "SELECT DISTINCT ON (agent_id) id FROM status_protocol ORDER BY agent_id, started_at DESC"
        );
    }

    #[test]
    fn select_with_condition() {
        let stmt = SelectStatement::new()
            .select("id")
            .from("users")
            .and_where("name = 'John'");

        assert_eq!(stmt.build().as_str(), "SELECT id FROM users WHERE (name = 'John')");
    }

    #[test]
    fn select_with_multiple_conditions() {
        let stmt = SelectStatement::new()
            .select("id")
            .from("users")
            .and_where("name = 'John'")
            .and_where("age > 25");

        assert_eq!(stmt.build().as_str(), "SELECT id FROM users WHERE (name = 'John') AND (age > 25)");
    }

    #[test]
    fn select_with_join() {
        let stmt = SelectStatement::new()
            .select("id")
            .from("users")
            .left_join("orders", "users.id = orders.user_id");

        assert_eq!(stmt.build().as_str(), "SELECT id FROM users LEFT JOIN orders ON users.id = orders.user_id");
    }

    #[test]
    fn select_with_inner_join() {
        let stmt = SelectStatement::new()
            .select("users.id, orders.order_id")
            .from("users")
            .inner_join("orders", "users.id = orders.user_id");

        assert_eq!(
            stmt.build().as_str(),
            "SELECT users.id, orders.order_id FROM users INNER JOIN orders ON users.id = orders.user_id"
        );
    }

    #[test]
    fn select_with_join_and_args() {
        let stmt = SelectStatement::new()
            .select("users.id, orders.order_id")
            .from("users")
            .join_with_args(
                "LEFT JOIN",
                "orders",
                "users.id = orders.user_id AND orders.status = $n",
                vec!["completed".to_string()],
            )
            .unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "SELECT users.id, orders.order_id FROM users LEFT JOIN orders ON users.id = orders.user_id AND \
             orders.status = $1"
        );
    }

    #[test]
    fn select_with_order_by_and_limit() {
        let stmt = SelectStatement::new()
            .select("id")
            .from("users")
            .order_by("id")
            .limit(5);

        assert_eq!(stmt.build().as_str(), "SELECT id FROM users ORDER BY id LIMIT 5");
    }

    #[test]
    fn select_with_offset() {
        let stmt = SelectStatement::new()
            .select("id")
            .from("users")
            .order_by("id")
            .limit(5)
            .offset(10);

        assert_eq!(stmt.build().as_str(), "SELECT id FROM users ORDER BY id LIMIT 5 OFFSET 10");
    }

    #[test]
    fn select_with_group_by() {
        let stmt = SelectStatement::new()
            .select("country")
            .from("users")
            .group_by("country");

        assert_eq!(stmt.build().as_str(), "SELECT country FROM users GROUP BY country");
    }

    #[test]
    fn select_with_having() {
        let stmt = SelectStatement::new()
            .select("country")
            .from("users")
            .group_by("country")
            .having("COUNT(*) > 5");

        assert_eq!(stmt.build().as_str(), "SELECT country FROM users GROUP BY country HAVING (COUNT(*) > 5)");
    }

    #[test]
    fn select_with_args() {
        let stmt = SelectStatement::new()
            .select("id")
            .from("users")
            .and_where_with_args("name = $n", vec!["John".to_string()])
            .unwrap();

        assert_eq!(stmt.build().as_str(), "SELECT id FROM users WHERE (name = $1)");
    }

    #[test]
    fn select_with_lock() {
        let stmt = SelectStatement::new().select("id").from("users").lock(LockMode::Update);
        assert_eq!(stmt.build().as_str(), "SELECT id FROM users FOR UPDATE");
    }

    #[test]
    fn select_with_skip_locked() {
        let stmt = SelectStatement::new()
            .select("id")
            .from("users")
            .lock(LockMode::Update)
            .skip_locked();

        assert_eq!(stmt.build().as_str(), "SELECT id FROM users FOR UPDATE SKIP LOCKED");
    }

    #[test]
    fn select_with_no_wait() {
        let stmt = SelectStatement::new()
            .select("id")
            .from("users")
            .lock(LockMode::Update)
            .no_wait();

        assert_eq!(stmt.build().as_str(), "SELECT id FROM users FOR UPDATE NOWAIT");
    }

    #[test]
    fn test_with_cte() {
        let sub_select = SelectStatement::new()
            .select("id, inserted_at")
            .from("customer_contacts")
            .and_where("attrs->>'ticketNo' IS NOT NULL")
            .order_by("inserted_at");

        let main_query = SelectStatement::new()
            .with_cte("distinct_tasks", sub_select)
            .unwrap()
            .select("COUNT(*)")
            .from("distinct_tasks");

        let sql = main_query.build();

        assert_eq!(
            sql.as_str(),
            "WITH distinct_tasks AS (SELECT id, inserted_at FROM customer_contacts WHERE (attrs->>'ticketNo' IS NOT \
             NULL) ORDER BY inserted_at) SELECT COUNT(*) FROM distinct_tasks"
        );
    }

    #[test]
    fn select_macro() {
        let mut stmt = SelectStatement::new().from("users");
        stmt = select!(stmt, "COALESCE(name, $1)", "unknown").unwrap();
        assert_eq!(stmt.build().as_str(), "SELECT COALESCE(name, $1) FROM users");
    }

    #[test]
    fn join_macro() {
        let mut stmt = SelectStatement::new().select("*").from("users");
        stmt =
            join!(stmt, "LEFT JOIN", "orders", "users.id = orders.user_id AND orders.status = $1", "active").unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "SELECT * FROM users LEFT JOIN orders ON users.id = orders.user_id AND orders.status = $1"
        );
    }

    #[test]
    fn order_by_macro() {
        let mut stmt = SelectStatement::new().select("*").from("users");
        stmt =
            order_by!(stmt, "CASE WHEN status = $1 THEN 0 WHEN status = $2 THEN 1 END", "active", "pending").unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "SELECT * FROM users ORDER BY CASE WHEN status = $1 THEN 0 WHEN status = $2 THEN 1 END"
        );
    }

    #[test]
    fn and_where_macro_heterogeneous_args() {
        let mut stmt = SelectStatement::new().select("*").from("users");
        stmt = and_where!(stmt, "name = $1 AND age > $2", "John", 25i32).unwrap();
        assert_eq!(stmt.build().as_str(), "SELECT * FROM users WHERE (name = $1 AND age > $2)");
    }

    #[test]
    fn and_where_macro_reused_placeholder() {
        let mut stmt = SelectStatement::new().select("*").from("users");
        stmt = and_where!(stmt, "(name = $1 AND age > $2) OR (name = $1 AND age < $3)", "John", 25i32, 18i32).unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "SELECT * FROM users WHERE ((name = $1 AND age > $2) OR (name = $1 AND age < $3))"
        );
    }

    #[test]
    fn or_where_macro() {
        let mut stmt = SelectStatement::new().select("*").from("users");
        stmt = and_where!(stmt, "name = $1", "John").unwrap();
        stmt = or_where!(stmt, "age > $1", 25i32).unwrap();

        assert_eq!(stmt.build().as_str(), "SELECT * FROM users WHERE (name = $1) OR (age > $2)");
    }

    #[test]
    fn and_where_macro_with_existing_args() {
        let mut stmt = SelectStatement::new()
            .select("*")
            .from("users")
            .and_where_with_args("status = $n", vec!["active".to_string()])
            .unwrap();
        stmt = and_where!(stmt, "name = $1 AND age > $2", "John", 25i32).unwrap();

        assert_eq!(stmt.build().as_str(), "SELECT * FROM users WHERE (status = $1) AND (name = $2 AND age > $3)");
    }

    #[test]
    fn test_with_recursive_cte() {
        let sub_select = SelectStatement::new()
            .select("id, inserted_at")
            .from("customer_contacts")
            .and_where("attrs->>'ticketNo' IS NOT NULL")
            .order_by("inserted_at");

        let main_query = SelectStatement::new()
            .with_recursive_cte("distinct_tasks", sub_select)
            .unwrap()
            .select("COUNT(*)")
            .from("distinct_tasks");

        let sql = main_query.build();

        assert_eq!(
            sql.as_str(),
            "WITH RECURSIVE distinct_tasks AS (SELECT id, inserted_at FROM customer_contacts WHERE \
             (attrs->>'ticketNo' IS NOT NULL) ORDER BY inserted_at) SELECT COUNT(*) FROM distinct_tasks"
        );
    }

    #[test]
    fn select_with_args_multiple() {
        let stmt = SelectStatement::new()
            .select_with_args("COALESCE(name, $n), COALESCE(city, $n)", vec!["unknown".to_string(), "Kiel".to_string()])
            .unwrap()
            .from("users");

        assert_eq!(stmt.build().as_str(), "SELECT COALESCE(name, $1), COALESCE(city, $2) FROM users");
    }

    #[test]
    fn join_with_args_multiple() {
        let stmt = SelectStatement::new()
            .select("users.id")
            .from("users")
            .join_with_args(
                "LEFT JOIN",
                "orders",
                "users.id = orders.user_id AND orders.status = $n AND orders.kind = $n",
                vec!["completed".to_string(), "online".to_string()],
            )
            .unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "SELECT users.id FROM users LEFT JOIN orders ON users.id = orders.user_id AND orders.status = $1 AND \
             orders.kind = $2"
        );
    }

    #[test]
    fn where_with_args_multiple() {
        let stmt = SelectStatement::new()
            .select("*")
            .from("users")
            .and_where_with_args("name = $n AND city = $n", vec!["John".to_string(), "Kiel".to_string()])
            .unwrap();

        assert_eq!(stmt.build().as_str(), "SELECT * FROM users WHERE (name = $1 AND city = $2)");
    }

    #[test]
    fn order_by_with_args_multiple() {
        let stmt = SelectStatement::new()
            .select("*")
            .from("users")
            .order_by_with_args(
                "CASE WHEN status = $n THEN 0 WHEN status = $n THEN 1 END",
                vec!["active".to_string(), "pending".to_string()],
            )
            .unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "SELECT * FROM users ORDER BY CASE WHEN status = $1 THEN 0 WHEN status = $2 THEN 1 END"
        );
    }

    #[test]
    fn with_args_counter_runs_across_calls() {
        let stmt = SelectStatement::new()
            .select_with_args("COALESCE(name, $n), COALESCE(city, $n)", vec!["unknown".to_string(), "Kiel".to_string()])
            .unwrap()
            .from("users")
            .join_with_args(
                "LEFT JOIN",
                "orders",
                "users.id = orders.user_id AND orders.status = $n",
                vec!["completed".to_string()],
            )
            .unwrap()
            .and_where_with_args("name = $n AND city = $n", vec!["John".to_string(), "Kiel".to_string()])
            .unwrap()
            .or_where_with_args("age > $n", vec!["25".to_string()])
            .unwrap()
            .order_by_with_args("CASE WHEN status = $n THEN 0 ELSE 1 END", vec!["active".to_string()])
            .unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "SELECT COALESCE(name, $1), COALESCE(city, $2) FROM users LEFT JOIN orders ON users.id = orders.user_id \
             AND orders.status = $3 WHERE (name = $4 AND city = $5) OR (age > $6) ORDER BY CASE WHEN status = $7 THEN \
             0 ELSE 1 END"
        );
        assert_eq!(stmt.args_count, 7);
    }

    #[test]
    fn and_where_macro_after_multi_arg_with_args() {
        let mut stmt = SelectStatement::new()
            .select("*")
            .from("users")
            .and_where_with_args("status = $n AND city = $n", vec!["active".to_string(), "Kiel".to_string()])
            .unwrap();

        stmt = and_where!(stmt, "name = $1 AND age > $2", "John", 25i32).unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "SELECT * FROM users WHERE (status = $1 AND city = $2) AND (name = $3 AND age > $4)"
        );
    }

    #[test]
    fn with_args_after_cte_continues_counter() {
        let sub_select = SelectStatement::new()
            .select("id")
            .from("customer_contacts")
            .and_where_with_args("kind = $n AND state = $n", vec!["call".to_string(), "open".to_string()])
            .unwrap();

        let stmt = SelectStatement::new()
            .with_cte("recent", sub_select)
            .unwrap()
            .select("*")
            .from("recent")
            .and_where_with_args("name = $n AND city = $n", vec!["John".to_string(), "Kiel".to_string()])
            .unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "WITH recent AS (SELECT id FROM customer_contacts WHERE (kind = $1 AND state = $2)) SELECT * FROM recent \
             WHERE (name = $3 AND city = $4)"
        );
        assert_eq!(stmt.args_count, 4);
    }

    #[test]
    fn cross_join_lateral() {
        let sub_select = SelectStatement::new()
            .select("t.*")
            .from("threads t")
            .and_where("t.forum_id = f.forum_id")
            .order_by("t.latest_message DESC")
            .limit(3);

        let stmt = SelectStatement::new()
            .select("t.*")
            .from("forums f")
            .cross_join_lateral(sub_select, "t")
            .unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "SELECT t.* FROM forums f CROSS JOIN LATERAL (SELECT t.* FROM threads t WHERE (t.forum_id = f.forum_id) \
             ORDER BY t.latest_message DESC LIMIT 3) t"
        );
    }

    #[test]
    fn with_args_after_cross_join_lateral_continues_counter() {
        let sub_select = SelectStatement::new()
            .select("t.*")
            .from("threads t")
            .and_where_with_args("t.forum_id = f.forum_id AND t.sticky = $n", vec![true])
            .unwrap();

        let stmt = SelectStatement::new()
            .select("t.*")
            .from("forums f")
            .cross_join_lateral(sub_select, "t")
            .unwrap()
            .and_where_with_args("f.forum_id = ANY($n)", vec![vec![1_i64, 2]])
            .unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "SELECT t.* FROM forums f CROSS JOIN LATERAL (SELECT t.* FROM threads t WHERE (t.forum_id = f.forum_id \
             AND t.sticky = $1)) t WHERE (f.forum_id = ANY($2))"
        );
        assert_eq!(stmt.args_count, 2);
    }

    #[test]
    fn cross_join_lateral_rejects_existing_args() {
        let result = SelectStatement::new()
            .select("*")
            .from("forums f")
            .and_where_with_args("f.forum_id = $n", vec![1_i64])
            .unwrap()
            .cross_join_lateral(SelectStatement::new().from("threads t"), "t");

        assert!(result.is_err());
    }

    #[test]
    fn with_args_rejects_too_few_args() {
        let result = SelectStatement::new()
            .select("*")
            .from("users")
            .and_where_with_args("name = $n AND city = $n", vec!["John".to_string()]);

        assert!(result.is_err());
    }

    #[test]
    fn with_args_rejects_too_many_args() {
        let result = SelectStatement::new()
            .select("*")
            .from("users")
            .and_where_with_args("name = $n", vec!["John".to_string(), "Kiel".to_string()]);

        assert!(result.is_err());
    }

    #[test]
    fn with_args_accepts_empty_args() {
        let stmt = SelectStatement::new()
            .select("*")
            .from("users")
            .and_where_with_args("active = true", Vec::<String>::new())
            .unwrap();

        assert_eq!(stmt.build().as_str(), "SELECT * FROM users WHERE (active = true)");
        assert_eq!(stmt.args_count, 0);
    }
}
