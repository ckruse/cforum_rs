pub mod config;
pub mod serde_tools;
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
