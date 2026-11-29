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

pub mod config;
pub mod serde_tools;
pub mod text;
pub mod time;
pub mod validations;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(thiserror::Error, Debug)]
pub enum CoreError {
    #[error("config error: {0}")]
    Config(#[from] config::ConfigError),

    #[error("sqlx error: {0}")]
    Sqlx(#[from] sqlx::Error),

    #[error("Authentication failed!")]
    AuthenticationFailed,

    #[error("forbidden")]
    Forbidden,

    #[error("general error: {0}")]
    General(String),

    #[error("Validation errors")]
    Validation(validations::FieldErrors),

    #[error("job error: {0}")]
    JobError(#[from] cf_jobs::JobError),

    #[error("query builder error: {0}")]
    QueryBuilder(#[from] sqlx::error::BoxDynError),
}

impl From<CoreError> for cf_jobs::WorkerError {
    fn from(error: CoreError) -> Self {
        match error {
            CoreError::Sqlx(_) | CoreError::JobError(_) => Self::Retry(error.to_string()),
            CoreError::Config(_)
            | CoreError::AuthenticationFailed
            | CoreError::Forbidden
            | CoreError::General(_)
            | CoreError::Validation(_)
            | CoreError::QueryBuilder(_) => Self::Permanent(error.to_string()),
        }
    }
}
