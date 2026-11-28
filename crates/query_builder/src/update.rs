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
use sqlx::{Arguments, SqlSafeStr, SqlStr};

use crate::{
    Condition, HasArgs, JunctionType, assert_sql_safe, push_where_clause, quote_column_string, quote_ident_string,
    sql_string,
};

#[derive(Default, Debug)]
pub struct UpdateStatement {
    pub table: String,
    pub fields: Vec<String>,

    pub conditions: Vec<Condition>,

    pub args: PgArguments,
    pub args_count: usize,

    pub returning: Option<String>,
}

impl HasArgs for UpdateStatement {
    fn args_mut(&mut self) -> (&mut PgArguments, &mut usize) {
        (&mut self.args, &mut self.args_count)
    }
}

impl UpdateStatement {
    pub fn new() -> Self {
        Default::default()
    }

    pub fn table(mut self, table: impl SqlSafeStr) -> Self {
        self.table = quote_ident_string(&sql_string(table));
        self
    }

    pub fn table_raw(mut self, table: impl SqlSafeStr) -> Self {
        self.table = sql_string(table);
        self
    }

    pub fn set<'q, T>(mut self, field: impl SqlSafeStr, value: T) -> Result<Self, BoxDynError>
    where
        T: sqlx::encode::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send,
    {
        let field = quote_column_string(&sql_string(field));

        self.fields.push(format!("{} = ${}", field, self.args_count + 1));
        self.args.add(value)?;
        self.args_count += 1;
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

    pub fn returning(mut self, field: impl SqlSafeStr) -> Self {
        self.returning = Some(sql_string(field));
        self
    }

    pub fn build(&self) -> SqlStr {
        assert_sql_safe(self.build_string())
    }

    pub(crate) fn build_string(&self) -> String {
        let mut query = format!("UPDATE {} SET {}", self.table, self.fields.join(", "));

        push_where_clause(&mut query, &self.conditions);

        if let Some(field) = &self.returning {
            query.push_str(&format!(" RETURNING {field}"));
        }

        query
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::and_where;

    #[test]
    fn update_with_one_field() {
        let stmt = UpdateStatement::new().table("users").set("name", "John").unwrap();
        assert_eq!(stmt.build().as_str(), "UPDATE \"users\" SET \"name\" = $1");
    }

    #[test]
    fn update_with_multiple_fields() {
        let stmt = UpdateStatement::new()
            .table("users")
            .set("name", "John".to_string())
            .unwrap()
            .set("age", 30)
            .unwrap();

        assert_eq!(stmt.build().as_str(), "UPDATE \"users\" SET \"name\" = $1, \"age\" = $2");
    }

    #[test]
    fn update_with_condition() {
        let stmt = UpdateStatement::new()
            .table("users")
            .set("name", "John".to_string())
            .unwrap()
            .and_where("id = 1");

        assert_eq!(stmt.build().as_str(), "UPDATE \"users\" SET \"name\" = $1 WHERE (id = 1)");
    }

    #[test]
    fn update_and_where_macro() {
        let mut stmt = UpdateStatement::new()
            .table("users")
            .set("name", "Jane".to_string())
            .unwrap();
        stmt = and_where!(stmt, "id = $1 AND active = $2", 42i32, true).unwrap();

        assert_eq!(stmt.build().as_str(), "UPDATE \"users\" SET \"name\" = $1 WHERE (id = $2 AND active = $3)");
    }

    #[test]
    fn update_with_multiple_conditions() {
        let stmt = UpdateStatement::new()
            .table("users")
            .set("name", "John".to_string())
            .unwrap()
            .and_where("id = 1")
            .and_where("active = true");

        assert_eq!(stmt.build().as_str(), "UPDATE \"users\" SET \"name\" = $1 WHERE (id = 1) AND (active = true)");
    }

    #[test]
    fn update_where_with_args_single() {
        let stmt = UpdateStatement::new()
            .table("users")
            .and_where_with_args("name = $n", vec!["John".to_string()])
            .unwrap();

        assert_eq!(stmt.build().as_str(), "UPDATE \"users\" SET  WHERE (name = $1)");
    }

    #[test]
    fn update_where_with_args_multiple() {
        let stmt = UpdateStatement::new()
            .table("users")
            .and_where_with_args("name = $n AND city = $n", vec!["John".to_string(), "Kiel".to_string()])
            .unwrap();

        assert_eq!(stmt.build().as_str(), "UPDATE \"users\" SET  WHERE (name = $1 AND city = $2)");
    }

    #[test]
    fn update_set_and_with_args_share_counter() {
        let stmt = UpdateStatement::new()
            .table("users")
            .set("name", "Jane".to_string())
            .unwrap()
            .and_where_with_args("city = $n AND state = $n", vec!["Kiel".to_string(), "open".to_string()])
            .unwrap()
            .or_where_with_args("age > $n", vec!["25".to_string()])
            .unwrap();

        assert_eq!(
            stmt.build().as_str(),
            "UPDATE \"users\" SET \"name\" = $1 WHERE (city = $2 AND state = $3) OR (age > $4)"
        );
        assert_eq!(stmt.args_count, 4);
    }

    #[test]
    fn update_a_table_named_like_a_keyword() {
        let stmt = UpdateStatement::new().table("user").set("name", "John").unwrap();

        assert_eq!(stmt.build().as_str(), "UPDATE \"user\" SET \"name\" = $1");
    }

    #[test]
    fn update_a_schema_qualified_table() {
        let stmt = UpdateStatement::new()
            .table("public.users")
            .set("name", "John")
            .unwrap();

        assert_eq!(stmt.build().as_str(), "UPDATE \"public\".\"users\" SET \"name\" = $1");
    }

    #[test]
    fn update_escapes_embedded_quotes() {
        let stmt = UpdateStatement::new().table("us\"ers").set("na\"me", "John").unwrap();

        assert_eq!(stmt.build().as_str(), "UPDATE \"us\"\"ers\" SET \"na\"\"me\" = $1");
    }

    #[test]
    fn update_does_not_split_a_column_name_at_the_dot() {
        let stmt = UpdateStatement::new().table("users").set("a.b", "John").unwrap();

        assert_eq!(stmt.build().as_str(), "UPDATE \"users\" SET \"a.b\" = $1");
    }

    #[test]
    fn update_table_raw_passes_through() {
        let stmt = UpdateStatement::new()
            .table_raw("public.\"weird.name\"")
            .set("name", "John")
            .unwrap();

        assert_eq!(stmt.build().as_str(), "UPDATE public.\"weird.name\" SET \"name\" = $1");
    }

    #[test]
    fn update_where_with_args_rejects_mismatch() {
        let result = UpdateStatement::new()
            .table("users")
            .and_where_with_args("name = $n AND city = $n", vec!["John".to_string()]);

        assert!(result.is_err());
    }
}
