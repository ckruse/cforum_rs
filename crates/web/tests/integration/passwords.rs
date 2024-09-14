use axum::body::Body;
use axum::http::{StatusCode, header};
use cf_domains::accounts;
use cf_fixtures::UserBuilder;
use pretty_assertions::assert_eq;
use serde_json::json;
use sqlx::PgPool;
use tower_sessions::SessionStore;

use super::App;

const ROOT: &str = "http://localhost:4001/";

fn location(response: &axum::http::Response<Body>) -> Option<&str> {
    response
        .headers()
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
}

async fn reset_token(user_id: i64, pool: &PgPool) -> String {
    accounts::create_password_reset_token(user_id, pool)
        .await
        .unwrap()
        .expect("token should be created")
}

async fn can_log_in(password: &str, pool: &PgPool) -> bool {
    accounts::authenticate_user("luke", password, pool).await.is_ok()
}

#[sqlx::test(migrations = "../../migrations")]
async fn reset_request_does_not_reveal_accounts(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().username("luke").create(&pool).await;

    let existing = cf_fixtures::post("/passwords/reset")
        .form(&[("login", "luke")])
        .send(&app.router)
        .await;
    let repeated = cf_fixtures::post("/passwords/reset")
        .form(&[("login", "luke")])
        .send(&app.router)
        .await;
    let unknown = cf_fixtures::post("/passwords/reset")
        .form(&[("login", "nobody")])
        .send(&app.router)
        .await;

    for response in [&existing, &repeated, &unknown] {
        assert_eq!(StatusCode::SEE_OTHER, response.status());
        assert_eq!(Some(ROOT), location(response));
        assert_eq!(
            Some(json!("Sofern der Account existiert wurde die Email verschickt!")),
            super::flash(&app.store, response).await
        );
    }

    let queued: Vec<String> =
        sqlx::query_scalar("SELECT payload->>'user_id' FROM jobs WHERE job_name = 'ResetPasswordMailerJob'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(vec![user.user_id.to_string()], queued);
}

#[sqlx::test(migrations = "../../migrations")]
async fn logged_in_users_are_redirected(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let cookie = super::session_cookie(super::logged_in_session(&app.store, &user).await);

    let requests = [
        ("GET /passwords/reset", cf_fixtures::get("/passwords/reset")),
        ("POST /passwords/reset", cf_fixtures::post("/passwords/reset").form(&[("login", "luke")])),
        ("GET /passwords/confirm", cf_fixtures::get("/passwords/confirm?token=abc")),
        (
            "POST /passwords/confirm",
            cf_fixtures::post("/passwords/confirm").form(&[
                ("token", "abc"),
                ("password", "a"),
                ("password_confirmation", "a"),
            ]),
        ),
    ];

    for (label, request) in requests {
        let response = request.cookie(cookie.clone()).send(&app.router).await;

        assert_eq!(StatusCode::SEE_OTHER, response.status(), "{label}");
        assert_eq!(Some(ROOT), location(&response), "{label}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn edit_requires_valid_token(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let token = reset_token(user.user_id, &pool).await;

    let valid = cf_fixtures::get(&format!("/passwords/confirm?token={token}"))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, valid.status());

    let invalid = cf_fixtures::get("/passwords/confirm?token=unknown")
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, invalid.status());
    assert_eq!(
        Some(json!("Das Reset-Token ist ungültig oder der User ist inaktiv!")),
        super::flash(&app.store, &invalid).await
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn update_validates_password(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("old-password")
        .create(&pool)
        .await;
    let token = reset_token(user.user_id, &pool).await;

    let invalid = [
        ("long-enough-pw", "different-pw-1", "stimmen nicht überein"),
        ("elevenchars", "elevenchars", "mindestens 12 Zeichen"),
    ];

    for (password, confirmation, error) in invalid {
        let response = cf_fixtures::post("/passwords/confirm")
            .form(&[
                ("token", &token),
                ("password", password),
                ("password_confirmation", confirmation),
            ])
            .send(&app.router)
            .await;

        assert_eq!(StatusCode::OK, response.status(), "{error}");
        assert!(super::body_text(response).await.contains(error), "{error}");
        assert!(can_log_in("old-password", &pool).await, "{error}");
    }

    let password = "ääääääääääää";
    let response = cf_fixtures::post("/passwords/confirm")
        .form(&[
            ("token", &token),
            ("password", password),
            ("password_confirmation", password),
        ])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(json!("Das Passwort wurde erfolgreich zurück gesetzt!")),
        super::flash(&app.store, &response).await
    );
    assert!(can_log_in(password, &pool).await);
    assert!(!can_log_in("old-password", &pool).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn update_rejects_invalid_token(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/passwords/confirm")
        .form(&[
            ("token", "unknown"),
            ("password", "long-enough-pw"),
            ("password_confirmation", "long-enough-pw"),
        ])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(json!("Das Reset-Token ist ungültig!")), super::flash(&app.store, &response).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn reset_logs_out_other_sessions(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let session = super::logged_in_session(&app.store, &user).await;

    let response = cf_fixtures::get("/login")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::TEMPORARY_REDIRECT, response.status());

    let token = reset_token(user.user_id, &pool).await;
    let response = cf_fixtures::post("/passwords/confirm")
        .form(&[
            ("token", &token),
            ("password", "long-enough-pw"),
            ("password_confirmation", "long-enough-pw"),
        ])
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let response = cf_fixtures::get("/login")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, response.status());
    assert!(app.store.load(&session).await.unwrap().is_none());
}
