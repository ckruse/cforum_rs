use axum::debug_handler;
use axum::response::IntoResponse;

pub mod passwords;

#[debug_handler]
pub async fn new() -> impl IntoResponse {
    ""
}

#[debug_handler]
pub async fn create() -> impl IntoResponse {
    ""
}

#[debug_handler]
pub async fn confirm() -> impl IntoResponse {
    ""
}
