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

use axum::http::{StatusCode, header};
use cf_domains::cites::CiteQuery;
use cf_fixtures::{CiteBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use serde_json::Value;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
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

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_is_not_found_beyond_last_page(pool: PgPool) {
    CiteBuilder::new().archived(true).create(&pool).await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get("/cites?p=2").send(&app.router).await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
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

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn voting_is_forbidden_for_anonymous_users(pool: PgPool) {
    let app = App::new(pool).await;
    let response = cf_fixtures::get("/cites/voting").send(&app.router).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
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

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn vote_returns_new_score_as_json(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let cite = CiteBuilder::new().create(&pool).await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::post(&format!("/cites/{}/vote", cite.cite_id))
        .form(&[("type", "up")])
        .header(header::ACCEPT, "application/json")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body: Value = serde_json::from_str(&super::body_text(response).await).unwrap();
    assert_eq!(body["vote"], "up");
    assert_eq!(body["score_title"], "Bewertung: +1");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn vote_without_json_redirects(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let cite = CiteBuilder::new().create(&pool).await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::post(&format!("/cites/{}/vote", cite.cite_id))
        .form(&[("type", "up")])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_is_forbidden_for_anonymous_users(pool: PgPool) {
    let app = App::new(pool).await;
    let response = cf_fixtures::get("/cites/new").send(&app.router).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_suggests_cite_and_redirects_to_it(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;

    let app = App::new(pool.clone()).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::post("/cites")
        .form(&[
            ("url", "https://example.org/"),
            ("author", "Jemand"),
            ("cite", "Ein Zitat"),
        ])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let cite = CiteQuery::new()
        .archived(false)
        .fetch_all(&pool)
        .await
        .unwrap()
        .remove(0);

    assert_eq!(super::location(&response), Some(format!("http://localhost:4001/cites/{}", cite.cite_id).as_str()));
    assert_eq!(cite.creator_user_id, Some(user.user_id));

    let jobs: Vec<(String, serde_json::Value)> = sqlx::query_as("SELECT job_name, payload FROM jobs ORDER BY job_name")
        .fetch_all(&pool)
        .await
        .unwrap();
    let payload = serde_json::json!({ "cite_id": cite.cite_id });

    assert_eq!(
        jobs,
        vec![
            ("IndexCiteJob".to_owned(), payload.clone()),
            ("NotifyNewCiteJob".to_owned(), payload)
        ]
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_without_cite_text_is_unprocessable(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::post("/cites")
        .form(&[("url", "https://example.org/"), ("author", "Jemand"), ("cite", "")])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn show_renders_cite_or_not_found(pool: PgPool) {
    let cite = CiteBuilder::new().create(&pool).await;

    let app = App::new(pool).await;
    let response = cf_fixtures::get(&format!("/cites/{}", cite.cite_id))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());
    assert!(
        super::body_text(response)
            .await
            .contains(&format!("Zitat #{}", cite.cite_id))
    );

    let response = cf_fixtures::get(&format!("/cites/{}", cite.cite_id + 1))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn edit_is_forbidden_for_non_admins(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let cite = CiteBuilder::new().create(&pool).await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get(&format!("/cites/{}/edit", cite.cite_id))
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_saves_changes_and_redirects(pool: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let cite = CiteBuilder::new().create(&pool).await;

    let app = App::new(pool.clone()).await;
    let session = super::logged_in_session(&app.store, &admin).await;
    let response = cf_fixtures::post(&format!("/cites/{}", cite.cite_id))
        .form(&[
            ("url", cite.url.as_str()),
            ("author", "Jemand"),
            ("cite", "Geändertes Zitat"),
            ("creator", "Einreicher"),
        ])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(super::location(&response), Some(format!("http://localhost:4001/cites/{}", cite.cite_id).as_str()));

    let updated = CiteQuery::new()
        .cite_id(cite.cite_id)
        .fetch_optional(&pool)
        .await
        .unwrap()
        .unwrap();

    assert_eq!((updated.cite.as_str(), updated.creator.as_deref()), ("Geändertes Zitat", Some("Einreicher")));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_is_forbidden_for_non_admins(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let cite = CiteBuilder::new().create(&pool).await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::post(&format!("/cites/{}/delete", cite.cite_id))
        .form(&[])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_removes_cite_and_redirects_to_index(pool: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let cite = CiteBuilder::new().create(&pool).await;

    let app = App::new(pool.clone()).await;
    let session = super::logged_in_session(&app.store, &admin).await;
    let response = cf_fixtures::post(&format!("/cites/{}/delete", cite.cite_id))
        .form(&[("confirmed", "1")])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(super::location(&response), Some("http://localhost:4001/cites"));
    assert!(
        CiteQuery::new()
            .cite_id(cite.cite_id)
            .fetch_optional(&pool)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_without_confirmation_renders_confirm_page(pool: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let cite = CiteBuilder::new().create(&pool).await;

    let app = App::new(pool.clone()).await;
    let session = super::logged_in_session(&app.store, &admin).await;
    let response = cf_fixtures::post(&format!("/cites/{}/delete", cite.cite_id))
        .form(&[("return_to", "http://localhost:4001/cites/voting")])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(r#"name="confirmed" value="1""#));
    assert!(body.contains(r#"name="return_to" value="http://localhost:4001/cites/voting""#));
    assert!(
        CiteQuery::new()
            .cite_id(cite.cite_id)
            .fetch_optional(&pool)
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_button_on_show_page_returns_to_list(pool: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let cite = CiteBuilder::new().create(&pool).await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &admin).await;
    let response = cf_fixtures::get(&format!("/cites/{}", cite.cite_id))
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    let body = super::body_text(response).await;

    assert!(body.contains(r#"data-confirm="Zitat wirklich löschen?""#));
    assert!(body.contains(r#"name="return_to" value="http://localhost:4001/cites/voting""#));
}
