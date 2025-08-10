use axum::http::StatusCode;
use cf_fixtures::{CiteBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrations = "../../migrations")]
async fn index_lists_only_archived_cites(pool: PgPool) {
    let archived = CiteBuilder::new().archived(true).create(&pool).await;
    let voting = CiteBuilder::new().create(&pool).await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get("/cites").send(&app.router).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(&format!("Zitat #{}", archived.cite_id)));
    assert!(!body.contains(&format!("Zitat #{}", voting.cite_id)));
}

#[sqlx::test(migrations = "../../migrations")]
async fn index_is_not_found_beyond_last_page(pool: PgPool) {
    CiteBuilder::new().archived(true).create(&pool).await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get("/cites?p=2").send(&app.router).await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrations = "../../migrations")]
async fn voting_lists_only_open_cites(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let archived = CiteBuilder::new().archived(true).create(&pool).await;
    let open = CiteBuilder::new().create(&pool).await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get("/cites/voting")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(&format!("action=\"http://localhost:4001/cites/{}/vote\"", open.cite_id)));
    assert!(!body.contains(&format!("Zitat #{}", archived.cite_id)));
}

#[sqlx::test(migrations = "../../migrations")]
async fn voting_is_forbidden_for_anonymous_users(pool: PgPool) {
    let app = App::new(pool).await;
    let response = cf_fixtures::get("/cites/voting").send(&app.router).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrations = "../../migrations")]
async fn voting_on_archived_cite_is_forbidden(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let cite = CiteBuilder::new().archived(true).create(&pool).await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::post(&format!("/cites/{}/vote", cite.cite_id))
        .form(&[("type", "up")])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}
