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
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::query::{Query, QueryAs, QueryScalar};
use sqlx::{Arguments, AssertSqlSafe, Postgres, SqlSafeStr, SqlStr};

pub mod delete;
pub mod insert;
pub mod select;
pub mod update;

pub use delete::*;
pub use insert::*;
pub use select::*;
pub use update::*;

pub fn sql_string(sql: impl SqlSafeStr) -> String {
    sql.into_sql_str().as_str().to_owned()
}

pub fn assert_sql_safe(sql: String) -> SqlStr {
    AssertSqlSafe(sql).into_sql_str()
}

pub fn escape_like(raw: &str) -> String {
    let mut escaped = String::with_capacity(raw.len());

    for c in raw.chars() {
        if matches!(c, '\\' | '%' | '_') {
            escaped.push('\\');
        }

        escaped.push(c);
    }

    escaped
}

pub(crate) fn quote_ident_string(raw: &str) -> String {
    raw.split('.').map(quote_column_string).collect::<Vec<_>>().join(".")
}

pub(crate) fn quote_column_string(raw: &str) -> String {
    format!("\"{}\"", raw.replace('"', "\"\""))
}

pub fn quote_ident(raw: &str) -> SqlStr {
    assert_sql_safe(quote_ident_string(raw))
}

pub fn quote_column(raw: &str) -> SqlStr {
    assert_sql_safe(quote_column_string(raw))
}

mod private {
    pub trait Sealed {}
}

pub trait LimitValue: private::Sealed {
    fn render(&self) -> String;
}

macro_rules! impl_limit_value {
    ($($t:ty),+ $(,)?) => {
        $(
            impl private::Sealed for $t {}

            impl LimitValue for $t {
                fn render(&self) -> String {
                    self.to_string()
                }
            }
        )+
    };
}

impl_limit_value!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

#[derive(Clone, Copy, Debug)]
pub enum JunctionType {
    And,
    Or,
}

#[derive(Debug)]
pub struct Condition {
    junction: JunctionType,
    condition: String,
}

pub(crate) fn push_where_clause(query: &mut String, conditions: &[Condition]) {
    for (i, cond) in conditions.iter().enumerate() {
        if i == 0 {
            query.push_str(" WHERE ");
        } else {
            query.push_str(match cond.junction {
                JunctionType::And => " AND ",
                JunctionType::Or => " OR ",
            });
        }

        query.push('(');
        query.push_str(&cond.condition);
        query.push(')');
    }
}

pub trait HasArgs {
    fn args_mut(&mut self) -> (&mut PgArguments, &mut usize);

    fn add_arg<'q, T>(&mut self, arg: T) -> Result<usize, BoxDynError>
    where
        T: sqlx::encode::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send,
    {
        let (args, count) = self.args_mut();
        args.add(arg)?;
        *count += 1;
        Ok(*count)
    }

    fn bind_placeholders<'q, T>(&mut self, sql: impl SqlSafeStr, args: Vec<T>) -> Result<String, BoxDynError>
    where
        T: sqlx::encode::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send,
    {
        let mut sql = sql_string(sql);
        let placeholders = sql.matches("$n").count();

        if placeholders != args.len() {
            return Err(
                format!("expected {} `$n` placeholder(s) to match {} argument(s)", placeholders, args.len()).into()
            );
        }

        let (pg_args, count) = self.args_mut();

        for arg in args {
            *count += 1;
            sql = sql.replacen("$n", &format!("${}", *count), 1);
            pg_args.add(arg)?;
        }

        Ok(sql)
    }
}

macro_rules! impl_query_conversions {
    ($($t:ty),+ $(,)?) => {
        $(
            impl $t {
                pub fn into_query<'q>(self) -> Query<'q, Postgres, PgArguments> {
                    let sql = self.build();
                    sqlx::query_with(sql, self.args)
                }

                pub fn into_query_as<'q, O>(self) -> QueryAs<'q, Postgres, O, PgArguments>
                where
                    O: for<'r> sqlx::FromRow<'r, PgRow>,
                {
                    let sql = self.build();
                    sqlx::query_as_with(sql, self.args)
                }

                pub fn into_query_scalar<'q, O>(self) -> QueryScalar<'q, Postgres, O, PgArguments>
                where
                    (O,): for<'r> sqlx::FromRow<'r, PgRow>,
                {
                    let sql = self.build();
                    sqlx::query_scalar_with(sql, self.args)
                }
            }
        )+
    };
}

impl_query_conversions!(SelectStatement, InsertStatement, UpdateStatement, DeleteStatement);

#[macro_export]
macro_rules! resolve_args {
    ($stmt:expr, $cond:expr, $($arg:expr),+ $(,)?) => {
        (|| -> Result<sqlx::SqlStr, sqlx::error::BoxDynError> {
            let positions: Vec<usize> = vec![
                $( $stmt.add_arg($arg)?, )+
            ];

            let mut cond: String = $crate::sql_string($cond);

            for i in (0..positions.len()).rev() {
                cond = cond.replace(
                    &format!("${}", i + 1),
                    &format!("${}", positions[i]),
                );
            }

            Ok($crate::assert_sql_safe(cond))
        })()
    };
}

#[macro_export]
macro_rules! select {
    ($stmt:expr, $field:expr, $($arg:expr),+ $(,)?) => {
        (|| {
            let mut stmt = $stmt;
            let field = $crate::resolve_args!(stmt, $field, $($arg),+)?;
            Ok::<_, sqlx::error::BoxDynError>(stmt.select(field))
        })()
    };
}

#[macro_export]
macro_rules! join {
    ($stmt:expr, $join_type:expr, $table:expr, $on:expr, $($arg:expr),+ $(,)?) => {
        (|| {
            let mut stmt = $stmt;
            let on = $crate::resolve_args!(stmt, $on, $($arg),+)?;
            let join_type = $crate::sql_string($join_type);
            let table = $crate::sql_string($table);
            let join_str = format!("{} {} ON {}", join_type, table, on.as_str());
            stmt.joins.push(join_str);
            Ok::<_, sqlx::error::BoxDynError>(stmt)
        })()
    };
}

#[macro_export]
macro_rules! and_where {
    ($stmt:expr, $cond:expr, $($arg:expr),+ $(,)?) => {
        (|| {
            let mut stmt = $stmt;
            let cond = $crate::resolve_args!(stmt, $cond, $($arg),+)?;
            Ok::<_, sqlx::error::BoxDynError>(stmt.and_where(cond))
        })()
    };
}

#[macro_export]
macro_rules! or_where {
    ($stmt:expr, $cond:expr, $($arg:expr),+ $(,)?) => {
        (|| {
            let mut stmt = $stmt;
            let cond = $crate::resolve_args!(stmt, $cond, $($arg),+)?;
            Ok::<_, sqlx::error::BoxDynError>(stmt.or_where(cond))
        })()
    };
}

#[macro_export]
macro_rules! order_by {
    ($stmt:expr, $field:expr, $($arg:expr),+ $(,)?) => {
        (|| {
            let mut stmt = $stmt;
            let field = $crate::resolve_args!(stmt, $field, $($arg),+)?;
            Ok::<_, sqlx::error::BoxDynError>(stmt.order_by(field))
        })()
    };
}

pub fn select() -> SelectStatement {
    SelectStatement::new()
}

pub fn insert() -> InsertStatement {
    InsertStatement::new()
}

pub fn update() -> UpdateStatement {
    UpdateStatement::new()
}

pub fn delete() -> DeleteStatement {
    DeleteStatement::new()
}

#[cfg(test)]
mod tests {
    use sqlx::Execute;

    use super::*;

    #[test]
    fn resolve_args_result_feeds_back_into_the_builder() {
        let mut stmt = select().from("users");
        let cond = resolve_args!(stmt, "name = $1 AND age > $2", "John", 25i32).unwrap();
        let stmt = stmt.and_where(cond);

        assert_eq!(stmt.build().as_str(), "SELECT * FROM users WHERE (name = $1 AND age > $2)");
    }

    #[test]
    fn limit_and_offset_accept_the_integer_primitives() {
        let stmt = select().from("users").limit(10u64).offset(20i32);

        assert_eq!(stmt.build().as_str(), "SELECT * FROM users LIMIT 10 OFFSET 20");
    }

    #[test]
    fn into_query_carries_the_sql() {
        let query = select().from("users").and_where("active = true").into_query();

        assert_eq!(query.sql().as_str(), "SELECT * FROM users WHERE (active = true)");
    }

    #[test]
    fn into_query_as_carries_the_sql() {
        let query = select().select("id").from("users").into_query_as::<(i64,)>();

        assert_eq!(query.sql().as_str(), "SELECT id FROM users");
    }

    #[test]
    fn into_query_scalar_carries_the_sql() {
        let query = insert()
            .table("users")
            .set("name", "John".to_string())
            .unwrap()
            .returning("id")
            .into_query_scalar::<i64>();

        assert_eq!(query.sql().as_str(), "INSERT INTO \"users\" (\"name\") VALUES ($1) RETURNING id");
    }

    #[test]
    fn quote_ident_splits_at_the_dot() {
        assert_eq!(quote_ident("users").as_str(), "\"users\"");
        assert_eq!(quote_ident("public.users").as_str(), "\"public\".\"users\"");
    }

    #[test]
    fn quote_column_keeps_the_dot() {
        assert_eq!(quote_column("a.b").as_str(), "\"a.b\"");
    }

    #[test]
    fn quoting_doubles_embedded_quotes() {
        assert_eq!(quote_ident("a\"b").as_str(), "\"a\"\"b\"");
        assert_eq!(quote_column("a\"b").as_str(), "\"a\"\"b\"");
    }

    #[test]
    fn quote_ident_makes_keywords_usable_in_from() {
        let stmt = select().from(quote_ident("user"));

        assert_eq!(stmt.build().as_str(), "SELECT * FROM \"user\"");
    }
}
