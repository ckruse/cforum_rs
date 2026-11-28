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

use crate::{HasArgs, assert_sql_safe, quote_column_string, quote_ident_string, sql_string};

#[derive(Default, Debug)]
pub struct InsertStatement {
    pub table: String,
    pub fields: Vec<String>,
    pub conditions: Vec<String>,

    pub args: PgArguments,
    pub args_count: usize,

    pub returning: Option<String>,
}

impl HasArgs for InsertStatement {
    fn args_mut(&mut self) -> (&mut PgArguments, &mut usize) {
        (&mut self.args, &mut self.args_count)
    }
}

impl InsertStatement {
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
        self.fields.push(quote_column_string(&sql_string(field)));
        self.args.add(value)?;
        self.args_count += 1;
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
        let fields = self.fields.join(", ");
        let mut query = format!("INSERT INTO {} ({}) VALUES (", self.table, fields);

        for i in 0..self.args_count {
            if i != 0 {
                query.push_str(", ");
            }
            query.push_str(&format!("${}", i + 1));
        }

        query.push(')');

        if let Some(returning) = &self.returning {
            query.push_str(&format!(" RETURNING {returning}"));
        }

        query
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_with_one_field() {
        let stmt = InsertStatement::new()
            .table("users")
            .set("name", "John".to_string())
            .unwrap()
            .build();
        assert_eq!(stmt.as_str(), "INSERT INTO \"users\" (\"name\") VALUES ($1)");
    }

    #[test]
    fn insert_with_multiple_fields() {
        let stmt = InsertStatement::new()
            .table("users")
            .set("name", "John".to_string())
            .unwrap()
            .set("age", 30)
            .unwrap()
            .build();
        assert_eq!(stmt.as_str(), "INSERT INTO \"users\" (\"name\", \"age\") VALUES ($1, $2)");
    }

    #[test]
    fn insert_with_no_fields() {
        let stmt = InsertStatement::new().table("users").build();
        assert_eq!(stmt.as_str(), "INSERT INTO \"users\" () VALUES ()");
    }

    #[test]
    fn insert_into_a_table_named_like_a_keyword() {
        let stmt = InsertStatement::new()
            .table("user")
            .set("name", "John".to_string())
            .unwrap()
            .build();

        assert_eq!(stmt.as_str(), "INSERT INTO \"user\" (\"name\") VALUES ($1)");
    }

    #[test]
    fn insert_into_a_schema_qualified_table() {
        let stmt = InsertStatement::new()
            .table("public.users")
            .set("name", "John".to_string())
            .unwrap()
            .build();

        assert_eq!(stmt.as_str(), "INSERT INTO \"public\".\"users\" (\"name\") VALUES ($1)");
    }

    #[test]
    fn insert_escapes_embedded_quotes() {
        let stmt = InsertStatement::new()
            .table("us\"ers")
            .set("na\"me", "John".to_string())
            .unwrap()
            .build();

        assert_eq!(stmt.as_str(), "INSERT INTO \"us\"\"ers\" (\"na\"\"me\") VALUES ($1)");
    }

    #[test]
    fn insert_does_not_split_a_column_name_at_the_dot() {
        let stmt = InsertStatement::new()
            .table("users")
            .set("a.b", "John".to_string())
            .unwrap()
            .build();

        assert_eq!(stmt.as_str(), "INSERT INTO \"users\" (\"a.b\") VALUES ($1)");
    }

    #[test]
    fn insert_table_raw_passes_through() {
        let stmt = InsertStatement::new()
            .table_raw("public.\"weird.name\"")
            .set("name", "John".to_string())
            .unwrap()
            .build();

        assert_eq!(stmt.as_str(), "INSERT INTO public.\"weird.name\" (\"name\") VALUES ($1)");
    }
}
