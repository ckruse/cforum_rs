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

use cf_core::CoreError;
use cf_domains::redirections::{self, AdminRedirectionColumn, RedirectionData};
use cf_fixtures::{RedirectionBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn data(path: &str, destination: &str, http_status: &str) -> RedirectionData {
    RedirectionData {
        path: path.to_owned(),
        destination: destination.to_owned(),
        http_status: http_status.to_owned(),
        comment: String::new(),
    }
}

fn validation_errors(err: CoreError) -> cf_core::validations::FieldErrors {
    let CoreError::Validation(errors) = err else {
        panic!("expected validation error, got {err:?}");
    };

    errors
}

async fn audit_acts(db: &PgPool, redirection_id: i64) -> Vec<String> {
    sqlx::query_scalar("SELECT act FROM auditing WHERE relation = 'redirections' AND relid = $1 ORDER BY auditing_id")
        .bind(redirection_id)
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_redirection_stores_values_and_audits(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let input = RedirectionData {
        comment: " Umzug ".to_owned(),
        ..data(" /alt ", " https://example.org/neu ", "308")
    };

    let redirection = redirections::create_redirection(&input, admin.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!("/alt", redirection.path);
    assert_eq!("https://example.org/neu", redirection.destination);
    assert_eq!(308, redirection.http_status);
    assert_eq!(Some("Umzug".to_owned()), redirection.comment);
    assert_eq!(vec!["create".to_owned()], audit_acts(&db, redirection.redirection_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_redirection_validates_input(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let err = redirections::create_redirection(&data("alt?x=1", "", "200"), admin.user_id, &mut conn)
        .await
        .unwrap_err();
    let errors = validation_errors(err);

    assert_eq!(
        vec![
            "Der Pfad muss mit genau einem / beginnen!",
            "Der Pfad darf keine Query-Parameter oder Anker enthalten!"
        ],
        errors.get("path")
    );
    assert_eq!(vec!["Bitte geben Sie ein Ziel an!"], errors.get("destination"));
    assert_eq!(vec!["Bitte wählen Sie einen gültigen HTTP-Statuscode aus!"], errors.get("http_status"));

    let err = redirections::create_redirection(&data("/gleich", "/gleich", "301"), admin.user_id, &mut conn)
        .await
        .unwrap_err();

    assert_eq!(vec!["Das Ziel darf nicht gleich dem Pfad sein!"], validation_errors(err).get("destination"));

    let err = redirections::create_redirection(&data("/x", "javascript:alert(1)", "301"), admin.user_id, &mut conn)
        .await
        .unwrap_err();

    assert_eq!(
        vec!["Das Ziel muss ein Pfad (beginnend mit /) oder eine http(s)-Adresse sein!"],
        validation_errors(err).get("destination")
    );

    let err = redirections::create_redirection(&data("/x", "//evil.example", "301"), admin.user_id, &mut conn)
        .await
        .unwrap_err();

    assert_eq!(
        vec!["Das Ziel muss ein Pfad (beginnend mit /) oder eine http(s)-Adresse sein!"],
        validation_errors(err).get("destination")
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_redirection_rejects_taken_path(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    RedirectionBuilder::new().path("/vergeben").create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let err = redirections::create_redirection(&data("/vergeben", "/", "301"), admin.user_id, &mut conn)
        .await
        .unwrap_err();

    assert_eq!(vec!["Für diesen Pfad gibt es bereits eine Weiterleitung!"], validation_errors(err).get("path"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_redirection_changes_values_and_audits(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let redirection_id = RedirectionBuilder::new().path("/alt").comment("alt").create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let updated =
        redirections::update_redirection(redirection_id, &data("/alt", "/neu", "302"), admin.user_id, &mut conn)
            .await
            .unwrap()
            .unwrap();

    assert_eq!("/neu", updated.destination);
    assert_eq!(302, updated.http_status);
    assert_eq!(None, updated.comment);
    assert_eq!(vec!["update".to_owned()], audit_acts(&db, redirection_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_redirection_removes_and_audits(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let redirection_id = RedirectionBuilder::new().path("/weg").create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let deleted = redirections::delete_redirection(redirection_id, admin.user_id, &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert_eq!("/weg", deleted.path);
    assert_eq!(None, redirections::get_redirection(redirection_id, &db).await.unwrap());
    assert_eq!(vec!["destroy".to_owned()], audit_acts(&db, redirection_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_admin_redirections_searches_sorts_and_pages(db: PgPool) {
    RedirectionBuilder::new()
        .path("/b")
        .destination("/ziel-forum")
        .create(&db)
        .await;
    RedirectionBuilder::new()
        .path("/a")
        .destination("/ziel-wiki")
        .http_status(302)
        .create(&db)
        .await;
    RedirectionBuilder::new()
        .path("/c_forum")
        .destination("/")
        .create(&db)
        .await;
    let mut conn = db.acquire().await.unwrap();

    let page = redirections::list_admin_redirections(None, AdminRedirectionColumn::Path, false, 1, 2, &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(3, page.total);
    assert_eq!(2, page.pages);
    assert_eq!(vec!["/a", "/b"], page.redirections.iter().map(|r| r.path.as_str()).collect::<Vec<_>>());

    let page =
        redirections::list_admin_redirections(Some("forum"), AdminRedirectionColumn::Path, true, 1, 50, &mut conn)
            .await
            .unwrap()
            .unwrap();

    assert_eq!(vec!["/c_forum", "/b"], page.redirections.iter().map(|r| r.path.as_str()).collect::<Vec<_>>());

    let page =
        redirections::list_admin_redirections(Some("_"), AdminRedirectionColumn::HttpStatus, true, 1, 50, &mut conn)
            .await
            .unwrap()
            .unwrap();

    assert_eq!(vec!["/c_forum"], page.redirections.iter().map(|r| r.path.as_str()).collect::<Vec<_>>());

    assert!(
        redirections::list_admin_redirections(None, AdminRedirectionColumn::Path, false, 3, 2, &mut conn)
            .await
            .unwrap()
            .is_none()
    );
}
