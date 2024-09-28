use axum::http::StatusCode;
use cf_core::config::Config;
use cf_domains::accounts;
use cf_fixtures::UserBuilder;
use jiff::{SignedDuration, Timestamp};
use pretty_assertions::{assert_eq, assert_ne};
use serde_json::json;
use sqlx::PgPool;
use tower_cookies::cookie::SameSite;
use tower_sessions::SessionStore;

use super::{App, SESSION_COOKIE};

#[sqlx::test(migrations = "../../migrations")]
async fn outdated_session_version_logs_out(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let session = super::logged_in_session(&app.store, &user).await;

    let response = cf_fixtures::get("/login")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::TEMPORARY_REDIRECT, response.status());

    sqlx::query("UPDATE users SET session_version = session_version + 1 WHERE user_id = $1")
        .bind(user.user_id)
        .execute(&pool)
        .await
        .unwrap();
    app.state.users.invalidate(&user.user_id).await;

    let response = cf_fixtures::get("/login")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, response.status());
    assert!(app.store.load(&session).await.unwrap().is_none());
}

#[sqlx::test(migrations = "../../migrations")]
async fn login_cycles_session_id(pool: PgPool) {
    let config = Config {
        secure_cookies: true,
        ..cf_fixtures::config()
    };
    let app = App::with_config(pool.clone(), config).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("secret")
        .create(&pool)
        .await;
    let fixated = super::session_with(&app.store, &[("flash", json!("hello"))]).await;

    let response = cf_fixtures::post("/login")
        .cookie(super::session_cookie(fixated))
        .form(&[("login", "luke"), ("password", "secret")])
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let session = super::set_cookie(&response, SESSION_COOKIE).expect("session cookie should be set");
    assert_eq!(Some(true), session.http_only());
    assert_eq!(Some(SameSite::Lax), session.same_site());
    assert_eq!(Some(true), session.secure());

    let new_id = super::session_id(&session);
    assert_ne!(fixated, new_id);
    assert!(app.store.load(&fixated).await.unwrap().is_none());

    let record = app.store.load(&new_id).await.unwrap().unwrap();
    assert_eq!(Some(&user.user_id.into()), record.data.get("user_id"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn failed_login_does_not_log_in(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    UserBuilder::new()
        .username("luke")
        .password("secret")
        .create(&pool)
        .await;
    UserBuilder::new()
        .username("leia")
        .password("secret")
        .unconfirmed()
        .create(&pool)
        .await;

    let cases = [
        ("wrong password", "luke", "wrong"),
        ("unconfirmed user", "leia", "secret"),
    ];

    for (case, login, password) in cases {
        let response = cf_fixtures::post("/login")
            .form(&[("login", login), ("password", password)])
            .send(&app.router)
            .await;
        assert_eq!(StatusCode::UNAUTHORIZED, response.status(), "{case}");

        let logged_in = match super::set_cookie(&response, SESSION_COOKIE) {
            Some(cookie) => app
                .store
                .load(&super::session_id(&cookie))
                .await
                .unwrap()
                .is_some_and(|record| record.data.contains_key("user_id")),
            None => false,
        };
        assert!(!logged_in, "{case}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn login_with_remember_me_sets_cookie(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("secret")
        .create(&pool)
        .await;

    let without = cf_fixtures::post("/login")
        .form(&[("login", "luke"), ("password", "secret")])
        .send(&app.router)
        .await;
    assert!(super::set_cookie(&without, "remember_me").is_none());

    let with = cf_fixtures::post("/login")
        .form(&[("login", "luke"), ("password", "secret"), ("remember_me", "true")])
        .send(&app.router)
        .await;
    let cookie = super::set_cookie(&with, "remember_me").expect("remember_me cookie should be set");
    let token = super::signed_value(&app.state.config, cookie).expect("cookie should be signed");

    let info = accounts::get_info_by_auth_token(&token, &pool).await.unwrap().unwrap();
    assert_eq!(user.user_id, info.user_id);
}

#[sqlx::test(migrations = "../../migrations")]
async fn logout_flushes_session_and_deletes_token(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let token = accounts::create_auth_token(user.user_id, Timestamp::now() + SignedDuration::from_hours(24), &pool)
        .await
        .unwrap();

    let response = cf_fixtures::post("/logout")
        .cookie(super::session_cookie(session))
        .cookie(super::signed_remember_me(&app.state.config, &token))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    assert!(app.store.load(&session).await.unwrap().is_none());

    let cookie = super::set_cookie(&response, "remember_me").expect("cookie should be removed");
    assert!(super::is_removal(&cookie), "{cookie}");
    assert!(accounts::get_info_by_auth_token(&token, &pool).await.unwrap().is_none());
}

#[sqlx::test(migrations = "../../migrations")]
async fn resend_offer_only_after_correct_password(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    UserBuilder::new()
        .username("leia")
        .email("leia@example.org")
        .password("secret")
        .unconfirmed()
        .create(&pool)
        .await;

    let cases = [("correct password", "secret", true), ("wrong password", "wrong", false)];

    for (case, password, offered) in cases {
        let response = cf_fixtures::post("/login")
            .form(&[("login", "leia"), ("password", password)])
            .send(&app.router)
            .await;
        assert_eq!(StatusCode::UNAUTHORIZED, response.status(), "{case}");

        let body = super::body_text(response).await;
        assert_eq!(offered, body.contains(r#"action="http://localhost:4001/register/resend""#), "{case}");
        assert_eq!(offered, body.contains(r#"name="email" value="leia@example.org""#), "{case}");
    }
}
