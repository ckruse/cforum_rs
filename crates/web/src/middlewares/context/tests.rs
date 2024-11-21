use std::collections::HashMap;

use axum::http::header;
use axum::middleware::from_fn_with_state;
use axum::{Json, Router};
use cf_domains::accounts::User;
use cf_domains::forums::ForumType;
use cf_domains::groups::PermissionType;
use cf_fixtures::{ForumBuilder, GroupBuilder, GroupUserBuilder, PermissionBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower_sessions::cookie::time::{Duration, OffsetDateTime};
use tower_sessions::session::{Id, Record};
use tower_sessions::{SessionManagerLayer, SessionStore};

use super::*;
use crate::MokaStore;
use crate::middlewares::url_rewrite;

const FORUM_HOST: &str = "localhost:4001";
const BLOG_HOST: &str = "blog.localhost:4001";

async fn echo(ctx: Ctx) -> Json<Value> {
    let mut visible: Vec<&str> = ctx.visible_forums.iter().map(|forum| forum.slug.as_str()).collect();
    visible.sort_unstable();

    Json(json!({
        "visible_forums": visible,
        "flash": ctx.flash,
        "current_forum": ctx.current_forum.as_ref().map(|forum| forum.slug.as_str()),
        "original_path": ctx.original_path,
        "is_blog": ctx.is_blog,
    }))
}

async fn load_ctx(state: &AppState, store: &MokaStore, session: Option<Id>, host: &str, uri: &str) -> Value {
    let router = Router::new()
        .fallback(echo)
        .layer(from_fn_with_state(state.clone(), load))
        .layer(from_fn_with_state(state.clone(), url_rewrite::forum_slug))
        .layer(SessionManagerLayer::new(store.clone()));

    let mut request = cf_fixtures::get(uri).header(header::HOST, host);

    if let Some(session) = session {
        request = request.cookie(format!("id={session}"));
    }

    let response = request.send(&router).await;
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();

    serde_json::from_slice(&body).unwrap()
}

async fn session(store: &MokaStore, data: HashMap<String, Value>) -> Id {
    let mut record = Record {
        id: Id::default(),
        data,
        expiry_date: OffsetDateTime::now_utc() + Duration::hours(1),
    };

    store.create(&mut record).await.unwrap();
    record.id
}

async fn logged_in(store: &MokaStore, user: &User) -> Id {
    session(
        store,
        HashMap::from([
            ("user_id".to_owned(), json!(user.user_id)),
            ("session_version".to_owned(), json!(user.session_version)),
        ]),
    )
    .await
}

#[sqlx::test(migrations = "../../migrations")]
async fn visible_forums_depend_on_user(pool: PgPool) {
    ForumBuilder::new()
        .slug("public")
        .standard_permission(PermissionType::Read)
        .create(&pool)
        .await;
    ForumBuilder::new()
        .slug("known")
        .standard_permission(PermissionType::KnownRead)
        .create(&pool)
        .await;
    let private = ForumBuilder::new()
        .slug("private")
        .standard_permission(PermissionType::Private)
        .create(&pool)
        .await;

    let user = UserBuilder::new().create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let granted = UserBuilder::new().create(&pool).await;
    let group = GroupBuilder::new().create(&pool).await;
    GroupUserBuilder::new().group(&group).user(&granted).create(&pool).await;
    PermissionBuilder::new()
        .group(&group)
        .forum(&private)
        .permission(PermissionType::Read)
        .create(&pool)
        .await;

    let state = cf_fixtures::app_state(pool).await;
    let store = MokaStore::new(10);

    let cases = [
        ("anonymous", None, json!(["public"])),
        ("user", Some(logged_in(&store, &user).await), json!(["known", "public"])),
        ("granted", Some(logged_in(&store, &granted).await), json!(["known", "private", "public"])),
        ("admin", Some(logged_in(&store, &admin).await), json!(["known", "private", "public"])),
    ];

    for (case, session, expected) in cases {
        let ctx = load_ctx(&state, &store, session, FORUM_HOST, "/").await;
        assert_eq!(expected, ctx["visible_forums"], "{case}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn flash_is_shown_once(pool: PgPool) {
    let state = cf_fixtures::app_state(pool).await;
    let store = MokaStore::new(10);
    let id = session(&store, HashMap::from([("flash".to_owned(), json!("hello"))])).await;

    assert_eq!(json!("hello"), load_ctx(&state, &store, Some(id), FORUM_HOST, "/").await["flash"]);

    let record = store.load(&id).await.unwrap().unwrap();
    assert!(!record.data.contains_key("flash"));

    assert_eq!(Value::Null, load_ctx(&state, &store, Some(id), FORUM_HOST, "/").await["flash"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn context_describes_request(pool: PgPool) {
    ForumBuilder::new().slug("self").create(&pool).await;
    ForumBuilder::new()
        .slug("blog")
        .forum_type(ForumType::Blog)
        .create(&pool)
        .await;
    let state = cf_fixtures::app_state(pool).await;
    let store = MokaStore::new(10);

    let cases = [
        (FORUM_HOST, "/self/x", json!("self"), "/self/x", false),
        (BLOG_HOST, "/post", json!("blog"), "/post", true),
    ];

    for (host, uri, current_forum, original_path, is_blog) in cases {
        let ctx = load_ctx(&state, &store, None, host, uri).await;

        assert_eq!(current_forum, ctx["current_forum"], "{host}{uri}");
        assert_eq!(json!(original_path), ctx["original_path"], "{host}{uri}");
        assert_eq!(json!(is_blog), ctx["is_blog"], "{host}{uri}");
    }
}

#[test]
fn url_flags_take_srt_for_signed_in_users_only() {
    assert_eq!(UrlFlags::default(), url_flags(None, true));
    assert_eq!(UrlFlags::default(), url_flags(Some("srt=yes"), false));

    for query in ["srt=yes", "srt", "p=2&srt=no"] {
        let flags = url_flags(Some(query), true);

        assert!(flags.show_read, "{query}");
        assert!(!flags.view_all, "{query}");
    }
}

#[test]
fn url_flag_pairs_have_a_fixed_order() {
    let flags = UrlFlags {
        view_all: true,
        show_read: true,
    };

    assert_eq!(vec![("view_all", "yes"), ("srt", "yes")], flags.pairs());
    assert!(UrlFlags::default().pairs().is_empty());
}
