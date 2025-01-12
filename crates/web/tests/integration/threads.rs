use axum::http::StatusCode;
use cf_domains::accounts::User;
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_domains::messages::Flags;
use cf_domains::settings::{OpenClose, Options};
use cf_fixtures::{
    ForumBuilder, InvisibleThreadBuilder, MessageBuilder, OpenedClosedThreadBuilder, ReadMessageBuilder,
    SettingsBuilder, SubscriptionBuilder, ThreadBuilder, UserBuilder,
};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

fn hours_ago(hours: i64) -> DateTime {
    (Timestamp::now() - SignedDuration::from_hours(hours))
        .to_zoned(TimeZone::UTC)
        .datetime()
        .into()
}

async fn public_forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(PermissionType::Read)
        .create(pool)
        .await
}

async fn get_body(app: &App, path: &str, user: Option<&User>) -> String {
    let mut request = cf_fixtures::get(path);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    let response = request.send(&app.router).await;
    assert_eq!(StatusCode::OK, response.status());

    super::body_text(response).await
}

#[sqlx::test(migrations = "../../migrations")]
async fn renders_message_tree(pool: PgPool) {
    let forum = public_forum(&pool, "tree").await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().subject("Wurzel"))
        .create(&pool)
        .await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .author("<script>alert(1)</script>")
        .subject("Antwort <b>fett</b>")
        .created_at(hours_ago(0))
        .create(&pool)
        .await;
    MessageBuilder::new()
        .thread(&thread)
        .parent(&answer)
        .subject("Unterantwort")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, "/all", None).await;

    assert!(body.contains(&format!("id=\"t{}\"", thread.thread_id)));
    assert!(body.contains(&format!("id=\"m{}\"", answer.message_id)));
    assert_eq!(2, body.matches("<li class=\"cf-message-answers\">").count());
    assert!(body.contains(&format!("<h2 class=\"subject-heading\" id=\"m{}-title\">", thread.message_id)));
    assert!(body.contains(&format!("aria-labelledby=\"m{}-title\"", thread.message_id)));
    assert!(body.contains("data-js=\"local-threads\""));
    assert!(!body.contains("<form method=\"post\""));
    assert!(body.contains("Unterantwort"));
    assert!(body.contains("&#60;script&#62;alert(1)&#60;/script&#62;"));
    assert!(body.contains("Antwort &#60;b&#62;fett&#60;/b&#62;"));
    assert!(!body.contains("<script>alert(1)</script>"));
    assert!(body.contains("<span class=\"num-messages\">3"));
    assert!(body.contains("class=\"cf-thread-forum-plate\""));
    assert!(body.contains("aufsteigend sortieren"));

    let body = get_body(&app, "/tree", None).await;

    assert!(body.contains(&format!("id=\"t{}\"", thread.thread_id)));
    assert!(!body.contains("class=\"cf-thread-forum-plate\""));
}

#[sqlx::test(migrations = "../../migrations")]
async fn restricts_threads_to_current_forum(pool: PgPool) {
    let forum = public_forum(&pool, "one").await;
    let other = public_forum(&pool, "two").await;
    ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().subject("Thread in eins"))
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&other)
        .message(MessageBuilder::new().subject("Thread in zwei"))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, "/one", None).await;

    assert!(body.contains("Thread in eins"));
    assert!(!body.contains("Thread in zwei"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn closed_threads_show_root_only(pool: PgPool) {
    let forum = public_forum(&pool, "closed").await;
    let user = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    MessageBuilder::new()
        .thread(&thread)
        .subject("Versteckte Antwort")
        .create(&pool)
        .await;
    OpenedClosedThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .state(OpenClose::Closed)
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, "/all", Some(&user)).await;

    assert!(body.contains("class=\"cf-thread threadlist closed\""));
    assert!(body.contains("Thread zugeklappt, Antworten ausgeblendet"));
    assert!(!body.contains("Versteckte Antwort"));
    assert!(!body.contains("aufsteigend sortieren"));

    let body = get_body(&app, "/all", None).await;

    assert!(body.contains("Versteckte Antwort"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn paginates_threads(pool: PgPool) {
    let forum = public_forum(&pool, "paged").await;
    SettingsBuilder::new()
        .forum_id(forum.forum_id)
        .options(Options {
            pagination: Some(2),
            ..Default::default()
        })
        .create(&pool)
        .await;

    for hours in 1..=3 {
        ThreadBuilder::new()
            .forum(&forum)
            .created_at(hours_ago(hours))
            .message(MessageBuilder::new().subject(format!("Thread {hours}")))
            .create(&pool)
            .await;
    }
    let app = App::new(pool).await;

    let body = get_body(&app, "/paged", None).await;

    assert!(body.contains("Thread 1"));
    assert!(body.contains("Thread 2"));
    assert!(!body.contains("Thread 3"));
    assert!(body.contains("class=\"cf-pages\""));
    assert!(body.contains("/paged?p=2"));
    assert!(!body.contains("cf-older-entries-archive"));

    let body = get_body(&app, "/paged?p=2", None).await;

    assert!(!body.contains("Thread 1"));
    assert!(body.contains("Thread 3"));
    assert!(body.contains("cf-older-entries-archive"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn hides_read_threads(pool: PgPool) {
    let forum = public_forum(&pool, "read").await;
    let user = UserBuilder::new().create(&pool).await;
    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(Options {
            hide_read_threads: Some(true),
            ..Default::default()
        })
        .create(&pool)
        .await;
    let read = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().subject("Gelesener Thread"))
        .create(&pool)
        .await;
    ReadMessageBuilder::new()
        .user(&user)
        .message_id(read.message_id)
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().subject("Neuer Thread"))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, "/all", Some(&user)).await;

    assert!(body.contains("Neuer Thread"));
    assert!(!body.contains("Gelesener Thread"));
    assert!(body.contains("gelesene Threads anzeigen"));

    let body = get_body(&app, "/all?srt=yes", Some(&user)).await;

    assert!(body.contains("Neuer Thread"));
    assert!(body.contains("Gelesener Thread"));
    assert!(body.contains("gelesene Threads ausblenden"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn marks_messages_with_classes(pool: PgPool) {
    let forum = public_forum(&pool, "classes").await;
    let user = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().user_id(user.user_id))
        .create(&pool)
        .await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .user_id(user.user_id)
        .flags(Flags {
            accepted: true,
            ..Default::default()
        })
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, "/all", Some(&user)).await;

    assert!(body.contains(&format!(
        "class=\"cf-message-header first highlighted-self has-accepted-answer\" id=\"m{}\"",
        thread.message_id
    )));
    assert!(body.contains(&format!(
        "class=\"cf-message-header highlighted-self accepted-answer\" id=\"m{}\"",
        answer.message_id
    )));
    assert!(body.contains("<span class=\"author original-poster\">"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn renders_action_forms_for_users(pool: PgPool) {
    let forum = public_forum(&pool, "actions").await;
    let user = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/15/actions")
        .create(&pool)
        .await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let nested = MessageBuilder::new()
        .thread(&thread)
        .parent(&answer)
        .create(&pool)
        .await;
    SubscriptionBuilder::new()
        .user(&user)
        .message(&answer)
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, "/actions?p=1", Some(&user)).await;
    let base = "http://localhost:4001/actions/2023/nov/15/actions";

    for action in ["close", "hide", "mark-read"] {
        assert!(body.contains(&format!("<form method=\"post\" action=\"{base}/{action}\"")));
    }

    assert!(body.contains(&format!("action=\"{base}/{}/interesting\"", thread.message_id)));
    assert!(body.contains(&format!("action=\"{base}/{}/subscribe\"", thread.message_id)));
    assert!(body.contains(&format!("action=\"{base}/{}/unsubscribe\"", answer.message_id)));
    assert!(body.contains(&format!("action=\"{base}/{}/interesting\"", nested.message_id)));
    assert!(!body.contains(&format!("action=\"{base}/{}/subscribe\"", nested.message_id)));

    assert!(body.contains("<input type=\"hidden\" name=\"return_to\" value=\"http://localhost:4001/actions\">"));
    assert!(!body.contains("data-js=\"local-threads\""));
}

#[sqlx::test(migrations = "../../migrations")]
async fn invalid_pages_are_not_found(pool: PgPool) {
    let forum = public_forum(&pool, "pages").await;
    SettingsBuilder::new()
        .forum_id(forum.forum_id)
        .options(Options {
            pagination: Some(2),
            ..Default::default()
        })
        .create(&pool)
        .await;

    for hours in 1..=3 {
        ThreadBuilder::new()
            .forum(&forum)
            .created_at(hours_ago(hours))
            .create(&pool)
            .await;
    }
    let app = App::new(pool).await;

    for path in [
        "/pages?p=0",
        "/pages?p=01",
        "/pages?p=abc",
        "/pages?p=",
        "/pages?p=3",
        "/pages?p=9223372036854775807",
        "/pages?p=99999999999999999999",
    ] {
        let response = cf_fixtures::get(path).send(&app.router).await;
        assert_eq!(StatusCode::NOT_FOUND, response.status(), "{path}");
    }

    for path in ["/pages", "/pages?p=1", "/pages?p=2"] {
        let response = cf_fixtures::get(path).send(&app.router).await;
        assert_eq!(StatusCode::OK, response.status(), "{path}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn url_flags_are_carried_along(pool: PgPool) {
    let forum = public_forum(&pool, "flags").await;
    SettingsBuilder::new()
        .forum_id(forum.forum_id)
        .options(Options {
            pagination: Some(1),
            ..Default::default()
        })
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(Options {
            hide_read_threads: Some(true),
            ..Default::default()
        })
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/15/flagged")
        .created_at(hours_ago(1))
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(2))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let base = "http://localhost:4001/flags";
    let mid = thread.message_id;

    let body = get_body(&app, "/flags?srt=yes", Some(&user)).await;

    assert!(body.contains(&format!("href=\"{base}?srt=yes&#38;p=2\"")));
    assert!(body.contains(&format!("href=\"{base}/2023/nov/15/flagged/{mid}?srt=yes#m{mid}\"")));
    assert!(body.contains(&format!("href=\"{base}/archive?srt=yes\"")));
    assert!(body.contains(&format!("action=\"{base}/2023/nov/15/flagged/close?srt=yes\"")));
    assert!(body.contains(&format!("<a href=\"{base}\">gelesene Threads ausblenden</a>")));

    let body = get_body(&app, "/flags", Some(&user)).await;

    assert!(body.contains(&format!("<a href=\"{base}?srt=yes\">gelesene Threads anzeigen</a>")));
    assert!(body.contains(&format!("href=\"{base}?p=2\"")));

    let body = get_body(&app, "/flags?srt=yes", None).await;

    assert!(!body.contains("srt=yes"));
}

async fn read_count(pool: &PgPool, user: &User) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM read_messages WHERE user_id = $1")
        .bind(user.user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn post_form(
    app: &App,
    path: &str,
    user: Option<&User>,
    form: &[(&str, &str)],
) -> axum::http::Response<axum::body::Body> {
    let mut request = cf_fixtures::post(path).form(form);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    request.send(&app.router).await
}

#[sqlx::test(migrations = "../../migrations")]
async fn mark_read_marks_thread_and_redirects_back(pool: PgPool) {
    let forum = public_forum(&pool, "markread").await;
    let user = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/mark-read")
        .create(&pool)
        .await;
    MessageBuilder::new().thread(&thread).create(&pool).await;
    MessageBuilder::new().thread(&thread).deleted(true).create(&pool).await;
    let app = App::new(pool.clone()).await;

    let return_to = "http://localhost:4001/all/unanswered?p=2";
    let response =
        post_form(&app, "/all/2023/nov/17/mark-read/mark-read", Some(&user), &[("return_to", return_to)]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(format!("{return_to}#t{}", thread.thread_id).as_str()), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Der Thread wurde erfolgreich als gelesen markiert.")),
        super::flash(&app.store, &response).await
    );
    assert_eq!(2, read_count(&pool, &user).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn mark_read_ignores_foreign_return_to(pool: PgPool) {
    let forum = public_forum(&pool, "markread").await;
    let user = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/mark-read")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let response =
        post_form(&app, "/all/2023/nov/17/mark-read/mark-read", Some(&user), &[("return_to", "https://evil.example/")])
            .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(format!("http://localhost:4001/all#t{}", thread.thread_id).as_str()), super::location(&response));
}

#[sqlx::test(migrations = "../../migrations")]
async fn mark_read_requires_login(pool: PgPool) {
    let forum = public_forum(&pool, "markread").await;
    let user = UserBuilder::new().create(&pool).await;
    ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/mark-read")
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let response = post_form(&app, "/all/2023/nov/17/mark-read/mark-read", None, &[]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(0, read_count(&pool, &user).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn mark_read_unknown_thread_is_not_found(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    let response = post_form(&app, "/all/2023/nov/17/unknown/mark-read", Some(&user), &[]).await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

async fn post_action(app: &App, path: &str, user: &User) -> axum::http::Response<axum::body::Body> {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::post(path)
        .form(&[])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn stored_open_state(pool: &PgPool, user: &User) -> Option<OpenClose> {
    sqlx::query_scalar("SELECT state FROM opened_closed_threads WHERE user_id = $1")
        .bind(user.user_id)
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
async fn open_and_close_read_thread_with_close_when_read(pool: PgPool) {
    let forum = public_forum(&pool, "closewhenread").await;
    let user = UserBuilder::new().create(&pool).await;
    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(Options {
            open_close_close_when_read: Some(true),
            ..Default::default()
        })
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/close-when-read")
        .create(&pool)
        .await;
    ReadMessageBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let body = get_body(&app, "/all", Some(&user)).await;
    assert!(body.contains("class=\"cf-thread threadlist closed\""));

    let response = post_action(&app, "/all/2023/nov/17/close-when-read/open", &user).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(OpenClose::Open), stored_open_state(&pool, &user).await);
    let body = get_body(&app, "/all", Some(&user)).await;
    assert!(!body.contains("class=\"cf-thread threadlist closed\""));

    let response = post_action(&app, "/all/2023/nov/17/close-when-read/close", &user).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(None, stored_open_state(&pool, &user).await);
    let body = get_body(&app, "/all", Some(&user)).await;
    assert!(body.contains("class=\"cf-thread threadlist closed\""));
}

#[sqlx::test(migrations = "../../migrations")]
async fn close_and_open_unread_thread_with_default_open(pool: PgPool) {
    let forum = public_forum(&pool, "defaultopen").await;
    let user = UserBuilder::new().create(&pool).await;
    ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/default-open")
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let response = post_action(&app, "/all/2023/nov/17/default-open/close", &user).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(OpenClose::Closed), stored_open_state(&pool, &user).await);

    let response = post_action(&app, "/all/2023/nov/17/default-open/open", &user).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(None, stored_open_state(&pool, &user).await);
}

async fn is_hidden(pool: &PgPool, user: &User) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM invisible_threads WHERE user_id = $1)")
        .bind(user.user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
async fn unhide_shows_thread_again_and_redirects_back(pool: PgPool) {
    let forum = public_forum(&pool, "unhide").await;
    let user = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/unhide")
        .create(&pool)
        .await;
    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let thread_anchor = format!("id=\"t{}\"", thread.thread_id);
    let body = get_body(&app, "/all", Some(&user)).await;
    assert!(!body.contains(&thread_anchor));

    let return_to = "http://localhost:4001/all?p=2";
    let response = post_form(&app, "/all/2023/nov/17/unhide/unhide", Some(&user), &[("return_to", return_to)]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(format!("{return_to}#t{}", thread.thread_id).as_str()), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Der Thread wurde erfolgreich wieder eingeblendet.")),
        super::flash(&app.store, &response).await
    );
    assert!(!is_hidden(&pool, &user).await);

    let body = get_body(&app, "/all", Some(&user)).await;
    assert!(body.contains(&thread_anchor));
}

#[sqlx::test(migrations = "../../migrations")]
async fn unhide_requires_login(pool: PgPool) {
    let forum = public_forum(&pool, "unhide").await;
    let user = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/unhide")
        .create(&pool)
        .await;
    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    let response = post_form(&app, "/all/2023/nov/17/unhide/unhide", None, &[]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert!(is_hidden(&pool, &user).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn unhide_unknown_thread_is_not_found(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    let response = post_form(&app, "/all/2023/nov/17/unknown/unhide", Some(&user), &[]).await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

fn subnav(body: &str) -> &str {
    let start = body.find("class=\"subnav cf-button-nav-list\"").expect("subnav");
    let end = start + body[start..].find("</nav>").expect("end of subnav");

    &body[start..end]
}

#[sqlx::test(migrations = "../../migrations")]
async fn subnav_of_thread_list(pool: PgPool) {
    let forum = public_forum(&pool, "navlist").await;
    let user = UserBuilder::new().create(&pool).await;
    ThreadBuilder::new().forum(&forum).create(&pool).await;
    let app = App::new(pool).await;

    let body = get_body(&app, "/navlist", None).await;
    assert!(subnav(&body).contains("aria-current=\"page\">Forum navlist</a>"));
    assert!(body.contains("/navlist/archive\">archivierte Beiträge</a>"));
    assert!(!body.contains("markiere alle Beiträge als gelesen"));
    assert!(!body.contains("ausgeblendete Threads"));

    let body = get_body(&app, "/navlist", Some(&user)).await;
    assert!(body.contains("action=\"http://localhost:4001/navlist/mark-all-read\""));
    assert!(body.contains("<input type=\"hidden\" name=\"p\" value=\"1\">"));
    assert!(body.contains("markiere alle Beiträge als gelesen"));
    assert!(body.contains("ausgeblendete Threads"));

    let body = get_body(&app, "/navlist/unanswered", None).await;
    assert!(!subnav(&body).contains("aria-current"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn forum_menu_links_forums_and_marks_the_current_one(pool: PgPool) {
    public_forum(&pool, "menuone").await;
    public_forum(&pool, "menutwo").await;
    let app = App::new(pool).await;

    let body = get_body(&app, "/menuone", None).await;
    let start = body.find("id=\"forum-menu\"").unwrap();
    let menu = &body[start..start + body[start..].find("</ul>").unwrap()];

    assert!(menu.contains("<a href=\"http://localhost:4001/all\">alle Foren</a>"));
    assert!(menu.contains("href=\"http://localhost:4001/all/stats\""));
    assert!(menu.contains("<li class=\"active\">"));
    assert!(menu.contains("<a href=\"http://localhost:4001/menuone\" aria-current=\"page\">Forum menuone</a>"));
    assert!(menu.contains("<a href=\"http://localhost:4001/menutwo\">Forum menutwo</a>"));
    assert!(menu.contains("href=\"http://localhost:4001/menutwo/stats\""));
    assert_eq!(1, menu.matches("aria-current").count());

    let body = get_body(&app, "/all", None).await;
    let start = body.find("id=\"forum-menu\"").unwrap();
    let menu = &body[start..start + body[start..].find("</ul>").unwrap()];

    assert!(menu.contains("<a href=\"http://localhost:4001/all\" aria-current=\"page\">alle Foren</a>"));
    assert!(!menu.contains("class=\"active\""));
}

#[sqlx::test(migrations = "../../migrations")]
async fn unlisted_forum_is_left_out_of_all(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("unlisted")
        .standard_permission(PermissionType::Read)
        .visible(false)
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let app = App::new(pool).await;
    let anchor = format!("id=\"t{}\"", thread.thread_id);

    assert!(!get_body(&app, "/all", None).await.contains(&anchor));
    assert!(get_body(&app, "/unlisted", None).await.contains(&anchor));
}

#[sqlx::test(migrations = "../../migrations")]
async fn unreadable_forum_list_is_not_found(pool: PgPool) {
    let private = ForumBuilder::new()
        .slug("private")
        .standard_permission(PermissionType::Private)
        .create(&pool)
        .await;
    ThreadBuilder::new().forum(&private).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool).await;

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get("/private")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());

    get_body(&app, "/private", Some(&admin)).await;
}

#[sqlx::test(migrations = "../../migrations")]
async fn hide_in_unreadable_forum_is_not_found(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("private")
        .standard_permission(PermissionType::Private)
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/private")
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post_form(&app, "/private/2023/nov/17/private/hide", Some(&user), &[]).await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());

    let hidden: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM invisible_threads WHERE user_id = $1")
        .bind(user.user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(0, hidden);
}
