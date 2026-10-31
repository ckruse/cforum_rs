pub mod config;
pub mod serde_tools;
pub mod text;
pub mod time;
pub mod validations;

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
