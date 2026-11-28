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

use crate::{Condition, HasArgs, JunctionType, assert_sql_safe, push_where_clause, sql_string};

#[derive(Default, Debug)]
pub struct DeleteStatement {
    pub table: String,
    pub conditions: Vec<Condition>,

    pub args: PgArguments,
    pub args_count: usize,
}

impl HasArgs for DeleteStatement {
    fn args_mut(&mut self) -> (&mut PgArguments, &mut usize) {
        (&mut self.args, &mut self.args_count)
    }
}

impl DeleteStatement {
    pub fn new() -> Self {
        Default::default()
    }

    pub fn from(mut self, table: impl SqlSafeStr) -> Self {
        self.table = sql_string(table);
        self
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

    pub fn build(&self) -> SqlStr {
        assert_sql_safe(self.build_string())
    }

    pub(crate) fn build_string(&self) -> String {
        let mut query = String::from("DELETE FROM ");
        query.push_str(&self.table);

        push_where_clause(&mut query, &self.conditions);

        query
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve_args;

    #[test]
    fn delete_without_condition() {
        let stmt = DeleteStatement::new().from("users").build();
        assert_eq!(stmt.as_str(), "DELETE FROM users");
    }

    #[test]
    fn delete_with_condition() {
        let stmt = DeleteStatement::new().from("users").and_where("name = 'John'").build();
        assert_eq!(stmt.as_str(), "DELETE FROM users WHERE (name = 'John')");
    }

    #[test]
    fn delete_with_multiple_conditions() {
        let stmt = DeleteStatement::new()
            .from("users")
            .and_where("name = 'John'")
            .and_where("age > 25")
            .build();

        assert_eq!(stmt.as_str(), "DELETE FROM users WHERE (name = 'John') AND (age > 25)");
    }

    #[test]
    fn delete_parenthesizes_or_inside_condition() {
        let stmt = DeleteStatement::new()
            .from("foo")
            .and_where("tenant_id = 5")
            .and_where("foo = 1 OR bar = 2")
            .build();

        assert_eq!(stmt.as_str(), "DELETE FROM foo WHERE (tenant_id = 5) AND (foo = 1 OR bar = 2)");
    }

    #[test]
    fn delete_with_or_where() {
        let stmt = DeleteStatement::new()
            .from("users")
            .and_where("a = 1")
            .or_where("b = 2")
            .build();

        assert_eq!(stmt.as_str(), "DELETE FROM users WHERE (a = 1) OR (b = 2)");
    }

    #[test]
    fn delete_or_where_with_args_counter_runs_across_junctions() {
        let stmt = DeleteStatement::new()
            .from("users")
            .and_where_with_args("name = $n", vec!["John"])
            .unwrap()
            .or_where_with_args("city = $n", vec!["Kiel"])
            .unwrap();

        assert_eq!(stmt.build().as_str(), "DELETE FROM users WHERE (name = $1) OR (city = $2)");
        assert_eq!(stmt.args_count, 2);
    }

    #[test]
    fn delete_resolve_args_macro() {
        let mut stmt = DeleteStatement::new().from("users");
        let cond = resolve_args!(stmt, "name = $1 AND age > $2", "John", 25i32).unwrap();
        let stmt = stmt.and_where(cond);

        assert_eq!(stmt.build().as_str(), "DELETE FROM users WHERE (name = $1 AND age > $2)");
    }

    #[test]
    fn delete_with_condition_and_argument() {
        let stmt = DeleteStatement::new()
            .from("users")
            .and_where_with_args("name = $n", vec!["John"])
            .unwrap();

        assert_eq!(stmt.build().as_str(), "DELETE FROM users WHERE (name = $1)");
    }

    #[test]
    fn delete_where_with_args_multiple() {
        let stmt = DeleteStatement::new()
            .from("users")
            .and_where_with_args("name = $n AND city = $n", vec!["John", "Kiel"])
            .unwrap();

        assert_eq!(stmt.build().as_str(), "DELETE FROM users WHERE (name = $1 AND city = $2)");
    }

    #[test]
    fn delete_where_with_args_counter_runs_across_calls() {
        let stmt = DeleteStatement::new()
            .from("users")
            .and_where_with_args("name = $n AND city = $n", vec!["John", "Kiel"])
            .unwrap()
            .and_where_with_args("state = $n AND kind = $n", vec!["open", "call"])
            .unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "DELETE FROM users WHERE (name = $1 AND city = $2) AND (state = $3 AND kind = $4)"
        );
        assert_eq!(stmt.args_count, 4);
    }

    #[test]
    fn delete_where_with_args_rejects_mismatch() {
        let result = DeleteStatement::new()
            .from("users")
            .and_where_with_args("name = $n AND city = $n", vec!["John"]);

        assert!(result.is_err());
    }
}
