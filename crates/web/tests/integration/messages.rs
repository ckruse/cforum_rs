use axum::body::Body;
use axum::http::{Response, StatusCode};
use cf_domains::accounts::User;
use cf_domains::badges::{Badge, BadgeType};
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_domains::messages::{Flags, MessageFormat};
use cf_domains::notifications::ObjectType;
use cf_domains::settings::{Options, StandardView};
use cf_domains::threads::Thread;
use cf_fixtures::{
    BadgeBuilder, BadgeUserBuilder, ForumBuilder, MessageBuilder, NotificationBuilder, SettingsBuilder, ThreadBuilder,
    UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const SLUG: &str = "/2024/nov/17/show";
const UUID: &str = "5f0c9a7e-1b2d-4c3e-8f4a-6b7c8d9e0f1a";

async fn writable_forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(PermissionType::Write)
        .create(pool)
        .await
}

async fn public_forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(PermissionType::Read)
        .create(pool)
        .await
}

async fn thread(pool: &PgPool, forum: &Forum) -> Thread {
    ThreadBuilder::new()
        .forum(forum)
        .slug(SLUG)
        .message(MessageBuilder::new().subject("Wurzel").content("Inhalt der Wurzel"))
        .create(pool)
        .await
}

async fn badge(pool: &PgPool, badge_type: BadgeType) -> Badge {
    BadgeBuilder::new().badge_type(badge_type).create(pool).await
}

async fn user_with_badges(pool: &PgPool, score: i32, badges: &[&Badge]) -> User {
    let user = UserBuilder::new().score(score).create(pool).await;

    for badge in badges {
        BadgeUserBuilder::new().user(&user).badge(badge).create(pool).await;
    }

    user
}

fn message_path(forum: &Forum, message_id: i64) -> String {
    format!("/{}{SLUG}/{message_id}", forum.slug)
}

async fn get(app: &App, path: &str, user: Option<&User>, cookie: Option<&str>) -> Response<Body> {
    let mut request = cf_fixtures::get(path);

    if let Some(user) = user {
        let session = super::logged_in_session(&app.store, user).await;
        request = request.cookie(super::session_cookie(session));
    }

    if let Some(cookie) = cookie {
        request = request.cookie(cookie);
    }

    request.send(&app.router).await
}

async fn get_body(app: &App, path: &str, user: Option<&User>) -> String {
    let response = get(app, path, user, None).await;
    assert_eq!(StatusCode::OK, response.status());

    super::body_text(response).await
}

async fn read_ids(pool: &PgPool, user: &User) -> Vec<i64> {
    sqlx::query_scalar("SELECT message_id FROM read_messages WHERE user_id = $1 ORDER BY message_id")
        .bind(user.user_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn notification_oids(pool: &PgPool, user: &User) -> Vec<i64> {
    sqlx::query_scalar("SELECT oid FROM notifications WHERE recipient_id = $1 ORDER BY oid")
        .bind(user.user_id)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn user_with(pool: &PgPool, options: Options) -> User {
    let user = UserBuilder::new().create(pool).await;
    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(options)
        .create(pool)
        .await;

    user
}

#[sqlx::test(migrations = "../../migrations")]
async fn renders_message_with_escaped_content(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .subject("Antwort")
        .content("<script>alert(1)</script>")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, answer.message_id), None).await;

    assert!(body.contains(&format!("id=\"m{}\"", answer.message_id)));
    assert!(body.contains(&format!("id=\"tree-m{}\"", answer.message_id)));
    assert!(body.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!body.contains("<script>alert(1)</script>"));
    assert!(body.contains("Inhalt der Wurzel"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn renders_markdown_content(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .subject("Antwort")
        .content("# Titel\n\n*betont* und [Link](https://example.org/)[^1]\n\n[^1]: Fußnote\n-- \nSignatur")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, answer.message_id), None).await;
    let id = answer.message_id;

    assert!(body.contains("<h4>Titel</h4>"), "{body}");
    assert!(body.contains("<em>betont</em>"));
    assert!(body.contains("<a href=\"https://example.org/\" rel=\"nofollow noopener noreferrer\">Link</a>"));
    assert!(body.contains(&format!("<li id=\"fn-m{id}-1\" class=\"footnote-item\">")));
    assert!(body.contains("<div class=\"signature\">-- <br>\nSignatur\n</div>"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn renders_mentions(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let mentioned = UserBuilder::new().username("Gerda").create(&pool).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .subject("Antwort")
        .content("Hallo @Gerda!")
        .flags(Flags {
            mentions: vec![("Gerda".to_owned(), mentioned.user_id, false)],
            ..Flags::default()
        })
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, answer.message_id), None).await;

    assert!(body.contains(&format!("<a href=\"/users/{}\" class=\"mention registered-user\"", mentioned.user_id)));
    assert!(!body.contains("hervorgehobener Autor"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn renders_highlighted_mentions_with_status(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let mentioned = UserBuilder::new().username("Gerda").create(&pool).await;
    let viewer = user_with(
        &pool,
        Options {
            highlighted_users: vec!["gerda".to_owned()],
            ..Options::default()
        },
    )
    .await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .subject("Antwort")
        .content("Hallo @Gerda!")
        .flags(Flags {
            mentions: vec![("Gerda".to_owned(), mentioned.user_id, false)],
            ..Flags::default()
        })
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, answer.message_id), Some(&viewer)).await;

    assert!(body.contains("class=\"mention registered-user highlighted-user\""), "{body}");
    assert!(body.contains("@Gerda<span class=\"visually-hidden\"> (hervorgehobener Autor)</span></a>"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn outputs_html_postings_unchanged_and_converts_legacy_postings(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let html = MessageBuilder::new()
        .thread(&thread)
        .subject("HTML")
        .format(MessageFormat::Html)
        .content("<p class=\"html-posting\">*kein Markdown*</p>")
        .create(&pool)
        .await;
    let legacy = MessageBuilder::new()
        .thread(&thread)
        .subject("Alt")
        .format(MessageFormat::Cforum)
        .content("&lt;b&gt;*alt*&lt;/b&gt;<br />[code]x[/code]")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, html.message_id), None).await;
    assert!(body.contains("<p class=\"html-posting\">*kein Markdown*</p>"));

    let body = get_body(&app, &message_path(&forum, legacy.message_id), None).await;
    assert!(body.contains("<p>&lt;b&gt;*alt*&lt;/b&gt;<br>\n<code>x</code></p>"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn all_url_redirects_to_unlisted_forum(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("unlisted")
        .standard_permission(PermissionType::Read)
        .visible(false)
        .create(&pool)
        .await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;

    let response = get(&app, &format!("/all{SLUG}/{}", thread.message_id), None, None).await;

    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(
        Some(
            format!("http://localhost:4001{}#m{}", message_path(&forum, thread.message_id), thread.message_id).as_str()
        ),
        super::location(&response)
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn all_url_redirects_permanently_to_forum(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;

    let response = get(&app, &format!("/all{SLUG}/{}", thread.message_id), None, None).await;

    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(
        Some(
            format!("http://localhost:4001{}#m{}", message_path(&forum, thread.message_id), thread.message_id).as_str()
        ),
        super::location(&response)
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn unknown_or_invisible_messages_are_not_found(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let other_forum = public_forum(&pool, "other").await;
    let thread = thread(&pool, &forum).await;
    let deleted = MessageBuilder::new().thread(&thread).deleted(true).create(&pool).await;
    let below_deleted = MessageBuilder::new()
        .thread(&thread)
        .parent(&deleted)
        .create(&pool)
        .await;
    let other_thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/other")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    for path in [
        format!("/{}{SLUG}/abc", forum.slug),
        format!("/{}{SLUG}/{}", other_forum.slug, thread.message_id),
        message_path(&forum, other_thread.message_id),
        message_path(&forum, deleted.message_id),
        message_path(&forum, below_deleted.message_id),
        format!("/{}/2024/nov/17/unknown/{}", forum.slug, thread.message_id),
    ] {
        let response = get(&app, &path, None, None).await;
        assert_eq!(StatusCode::NOT_FOUND, response.status(), "{path}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn view_all_is_restricted_to_moderators(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let deleted = MessageBuilder::new().thread(&thread).deleted(true).create(&pool).await;
    let draft = MessageBuilder::new().thread(&thread).draft(true).create(&pool).await;
    let moderator_tools = badge(&pool, BadgeType::ModeratorTools).await;
    let moderator = user_with_badges(&pool, 0, &[&moderator_tools]).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let reader = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    for message_id in [deleted.message_id, draft.message_id] {
        let path = format!("{}?view_all=yes", message_path(&forum, message_id));

        for user in [None, Some(&reader)] {
            let response = get(&app, &path, user, None).await;
            assert_eq!(StatusCode::NOT_FOUND, response.status(), "{path}");
        }

        for user in [&moderator, &admin] {
            let response = get(&app, &path, Some(user), None).await;
            assert_eq!(StatusCode::OK, response.status(), "{path}");
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn deleted_message_shows_label_and_reason_but_no_content(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let deleted = MessageBuilder::new()
        .thread(&thread)
        .deleted(true)
        .content("geheimer Inhalt")
        .flags(Flags {
            reason: Some("spam".to_owned()),
            ..Flags::default()
        })
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &format!("{}?rm=thread", message_path(&forum, deleted.message_id)), None).await;

    assert!(body.contains("<span class=\"cf-posting-state\">gelöscht</span>"));
    assert!(body.contains("Dieser Beitrag wurde gelöscht: Beitrag ist Spam."));
    assert!(!body.contains("geheimer Inhalt"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn readmode_param_switches_between_thread_and_nested_view(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .content("Inhalt der Antwort")
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let path = message_path(&forum, answer.message_id);
    let url = format!("http://localhost:4001{path}");
    let mid = answer.message_id;

    let body = get_body(&app, &format!("{path}?rm=thread"), None).await;
    assert!(body.contains("Inhalt der Antwort"));
    assert!(!body.contains("Inhalt der Wurzel"));
    assert!(body.contains("aria-current=\"page\""));
    assert!(!body.contains("class=\"cf-thread-nested\""));
    assert!(body.contains("href=\"#thread-tree\""));
    assert!(!body.contains("href=\"#postings\""));
    assert!(body.contains("<h2 class=\"cf-heading\">Beitrag lesen</h2>"));
    assert!(body.contains(&format!("<h3 class=\"subject\" id=\"m{mid}-title\">")));
    assert!(body.contains(&format!("<h3 class=\"subject-heading\" id=\"tree-m{}-title\">", thread.message_id)));
    let nav = subnav(&body);
    assert!(nav.contains(&format!("<a href=\"{url}?rm=nested#m{mid}\">Nested-Ansicht</a>")));
    assert!(!nav.contains("Thread-Ansicht"));

    let body = get_body(&app, &format!("{path}?rm=nested"), Some(&user)).await;
    assert!(body.contains("Inhalt der Antwort"));
    assert!(body.contains("Inhalt der Wurzel"));
    assert!(body.contains("class=\"cf-thread-nested\""));
    assert!(body.contains("href=\"#postings\""));
    assert!(body.contains(&format!("href=\"#m{mid}\">Zum aktuellen Beitrag")));
    assert!(body.contains("<ol class=\"answers\" role=\"list\">"));
    assert!(!body.contains("Beitrag lesen"));
    assert!(body.contains(&format!("<h2 class=\"subject\" id=\"m{}-title\">", thread.message_id)));
    let nav = subnav(&body);
    assert!(nav.contains(&format!("<a href=\"{url}?rm=thread#m{mid}\">Thread-Ansicht</a>")));
    assert!(!nav.contains("Nested-Ansicht"));

    let body = get_body(&app, &format!("{}?rm=nested", message_path(&forum, thread.message_id)), None).await;
    assert!(!body.contains("Zum aktuellen Beitrag"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn readmode_cookie_applies_to_anonymous_users(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let app = App::new(pool).await;

    let response = get(&app, &message_path(&forum, answer.message_id), None, Some("cf_readmode=thread")).await;
    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(!body.contains("Inhalt der Wurzel"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn standard_view_setting_applies_to_signed_in_users(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = user_with(
        &pool,
        Options {
            standard_view: Some(StandardView::ThreadView),
            ..Default::default()
        },
    )
    .await;
    let app = App::new(pool).await;

    let response = get(&app, &message_path(&forum, answer.message_id), Some(&user), Some("cf_readmode=nested")).await;
    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(!body.contains("Inhalt der Wurzel"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn tree_links_keep_readmode_param_for_signed_in_users(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;

    let body = get_body(&app, &format!("{}?rm=thread", message_path(&forum, answer.message_id)), Some(&user)).await;

    assert!(body.contains(&format!("{}?rm=thread#m{}", message_path(&forum, thread.message_id), thread.message_id)));
}

#[sqlx::test(migrations = "../../migrations")]
async fn thread_view_marks_only_shown_message_read(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    let body = get_body(&app, &format!("{}?rm=thread", message_path(&forum, answer.message_id)), Some(&user)).await;

    assert_eq!(vec![answer.message_id], read_ids(&pool, &user).await);
    assert!(body.contains("visited"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn nested_view_marks_whole_thread_read(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    get_body(&app, &format!("{}?rm=nested", message_path(&forum, answer.message_id)), Some(&user)).await;

    let mut expected = vec![thread.message_id, answer.message_id];
    expected.sort_unstable();
    assert_eq!(expected, read_ids(&pool, &user).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn archived_threads_are_not_marked_read(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .archived(true)
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;

    get_body(&app, &message_path(&forum, thread.message_id), Some(&user)).await;

    assert!(read_ids(&pool, &user).await.is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
async fn showing_deletes_notifications_of_shown_messages(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let user = UserBuilder::new().create(&pool).await;
    NotificationBuilder::new()
        .recipient(&user)
        .oid(answer.message_id)
        .otype(ObjectType::MessageAnswer)
        .create(&pool)
        .await;
    NotificationBuilder::new()
        .recipient(&user)
        .oid(thread.message_id)
        .otype(ObjectType::MessageMention)
        .create(&pool)
        .await;
    NotificationBuilder::new()
        .recipient(&user)
        .oid(answer.message_id)
        .otype(ObjectType::Badge)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    get_body(&app, &format!("{}?rm=thread", message_path(&forum, answer.message_id)), Some(&user)).await;

    let mut expected = vec![thread.message_id, answer.message_id];
    expected.sort_unstable();
    assert_eq!(expected, notification_oids(&pool, &user).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn notifications_stay_when_deleting_is_disabled(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = user_with(
        &pool,
        Options {
            delete_read_notifications: Some(false),
            ..Default::default()
        },
    )
    .await;
    NotificationBuilder::new()
        .recipient(&user)
        .oid(thread.message_id)
        .otype(ObjectType::MessageAnswer)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    get_body(&app, &message_path(&forum, thread.message_id), Some(&user)).await;

    assert_eq!(vec![thread.message_id], notification_oids(&pool, &user).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn thread_url_redirects_to_root_message(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;

    let response = get(&app, &format!("/{}{SLUG}", forum.slug), None, None).await;

    assert_eq!(StatusCode::FOUND, response.status());
    assert_eq!(
        Some(
            format!("http://localhost:4001{}#m{}", message_path(&forum, thread.message_id), thread.message_id).as_str()
        ),
        super::location(&response)
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn unknown_thread_url_is_not_found(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let app = App::new(pool).await;

    let response = get(&app, &format!("/{}/2024/nov/17/unknown", forum.slug), None, None).await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}

#[sqlx::test(migrations = "../../migrations")]
async fn archived_thread_shows_notice(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let archived = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .archived(true)
        .create(&pool)
        .await;
    let other = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/17/current")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, archived.message_id), None).await;
    assert!(body.contains("Dieser Thread ist archiviert."));

    let body = get_body(&app, &format!("/{}/2024/nov/17/current/{}", forum.slug, other.message_id), None).await;
    assert!(!body.contains("Dieser Thread ist archiviert."));
}

#[sqlx::test(migrations = "../../migrations")]
async fn forum_links_offer_login_only_to_anonymous_users(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let path = message_path(&forum, thread.message_id);

    let body = get_body(&app, &path, None).await;
    assert!(body.contains("class=\"forum-links\""));
    assert!(body.contains(">Forum show</a>"));
    assert!(body.contains("rel=\"nofollow\">anmelden</a>"));
    assert!(body.contains("rel=\"nofollow\">Benutzerkonto erstellen</a>"));

    let body = get_body(&app, &path, Some(&user)).await;
    assert!(body.contains("class=\"forum-links\""));
    assert!(!body.contains(">anmelden</a>"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn permalink_of_active_posting_is_current(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let app = App::new(pool).await;

    let body = get_body(&app, &format!("{}?rm=nested", message_path(&forum, answer.message_id)), None).await;

    let answer_link = format!(
        "<a class=\"permalink\" href=\"http://localhost:4001{}#m{}\" aria-current=\"true\">",
        message_path(&forum, answer.message_id),
        answer.message_id
    );
    let root_link = format!(
        "<a class=\"permalink\" href=\"http://localhost:4001{}#m{}\" aria-current",
        message_path(&forum, thread.message_id),
        thread.message_id
    );
    assert!(body.contains(&answer_link));
    assert!(!body.contains(&root_link));
}

#[sqlx::test(migrations = "../../migrations")]
async fn posting_header_shows_plate_signed_score_and_versions(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .message(MessageBuilder::new().upvotes(3).downvotes(1).edit_author("Editor"))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &format!("{}?rm=thread", message_path(&forum, thread.message_id)), None).await;

    assert!(body.contains(">Forum show</a>"));
    assert!(body.contains("class=\"cf-thread-forum-plate\""));
    assert!(body.contains("<span class=\"votes\">+2</span>"));
    assert!(body.contains("Bewertung: +2"));
    assert!(body.contains("wiki.selfhtml.org/wiki/SELFHTML:Forum/Bewertungsregeln"));
    assert!(body.contains(&format!("{}/{}/versions", SLUG, thread.message_id)));
}

#[sqlx::test(migrations = "../../migrations")]
async fn answer_link_depends_on_forum_permission(pool: PgPool) {
    let read_only = public_forum(&pool, "readonly").await;
    let writable = writable_forum(&pool, "writable").await;
    let ro_thread = ThreadBuilder::new()
        .forum(&read_only)
        .slug("/2024/nov/17/read-only")
        .create(&pool)
        .await;
    let rw_thread = thread(&pool, &writable).await;
    let app = App::new(pool).await;

    let body =
        get_body(&app, &format!("/{}/2024/nov/17/read-only/{}", read_only.slug, ro_thread.message_id), None).await;
    assert!(!body.contains("Antwort verfassen"));

    let body = get_body(&app, &message_path(&writable, rw_thread.message_id), None).await;
    assert!(body.contains(&format!("{}/{}/new\" rel=\"nofollow\"", SLUG, rw_thread.message_id)));
    assert!(body.contains("Antwort mit Zitat verfassen"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn no_answer_link_in_archived_threads(pool: PgPool) {
    let forum = writable_forum(&pool, "show").await;
    let archived = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .archived(true)
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, archived.message_id), None).await;
    assert!(!body.contains("Antwort verfassen"));
    assert!(body.contains("href=\"mailto:projekt@selfhtml.org\""));
}

#[sqlx::test(migrations = "../../migrations")]
async fn edit_link_only_for_owners(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let author = UserBuilder::new().create(&pool).await;
    let stranger = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .message(MessageBuilder::new().user_id(author.user_id))
        .create(&pool)
        .await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));

    let body = get_body(&app, &path, Some(&author)).await;
    assert!(body.contains(&format!("{}/{}/edit", SLUG, thread.message_id)));

    let body = get_body(&app, &path, Some(&stranger)).await;
    assert!(!body.contains("Beitrag bearbeiten"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn anonymous_authors_edit_by_cookie_without_page_cache(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .message(MessageBuilder::new().uuid(UUID))
        .create(&pool)
        .await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));
    let owner_cookie = format!("cforum_user={UUID}");

    let body = get_body(&app, &path, None).await;
    assert!(!body.contains("Beitrag bearbeiten"));

    let response = get(&app, &path, None, Some(&owner_cookie)).await;
    assert_eq!(StatusCode::OK, response.status());
    assert!(super::body_text(response).await.contains("Beitrag bearbeiten"));

    let response = get(&app, &path, None, Some("cforum_user=someone-else")).await;
    assert!(!super::body_text(response).await.contains("Beitrag bearbeiten"));

    let body = get_body(&app, &path, None).await;
    assert!(!body.contains("Beitrag bearbeiten"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn user_actions_and_mail_link_for_signed_in_users(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let author = UserBuilder::new().create(&pool).await;
    let reader = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .message(MessageBuilder::new().user_id(author.user_id))
        .create(&pool)
        .await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));

    let body = get_body(&app, &path, None).await;
    assert!(!body.contains("markiere Beitrag als ungelesen"));
    assert!(!body.contains("Nachricht an den Autor"));
    assert!(body.contains("Beitrag melden"));

    let body = get_body(&app, &path, Some(&reader)).await;
    assert!(body.contains("markiere Beitrag als ungelesen"));
    assert!(body.contains("Beitrag als interessant markieren"));
    assert!(body.contains("Baum abonnieren"));
    assert!(body.contains(&format!("mails/new?message_id={}", thread.message_id)));
    assert!(!body.contains("Tags neu vergeben"));

    let body = get_body(&app, &path, Some(&author)).await;
    assert!(!body.contains("Nachricht an den Autor"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn vote_buttons_need_badges(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let upvoter = user_with_badges(&pool, 10, &[&badge(&pool, BadgeType::Upvote).await]).await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));
    let upvote = format!("{}/{}/upvote", SLUG, thread.message_id);
    let downvote = format!("{}/{}/downvote", SLUG, thread.message_id);

    let body = get_body(&app, &path, None).await;
    assert!(!body.contains(&upvote));
    assert!(body.contains("vote-button vote-up unavailable"));

    let body = get_body(&app, &path, Some(&upvoter)).await;
    assert!(body.contains(&upvote));
    assert!(!body.contains(&downvote));
    assert!(body.contains("vote-button vote-down unavailable"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn retag_link_for_retag_badge(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let retagger = user_with_badges(&pool, 0, &[&badge(&pool, BadgeType::Retag).await]).await;
    let reader = UserBuilder::new().create(&pool).await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));

    assert!(
        get_body(&app, &path, Some(&retagger))
            .await
            .contains("Tags neu vergeben")
    );
    assert!(!get_body(&app, &path, Some(&reader)).await.contains("Tags neu vergeben"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn thread_starter_may_accept_answers(pool: PgPool) {
    let forum = writable_forum(&pool, "show").await;
    let starter = UserBuilder::new().create(&pool).await;
    let reader = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .message(MessageBuilder::new().user_id(starter.user_id))
        .create(&pool)
        .await;
    let answer = MessageBuilder::new().thread(&thread).create(&pool).await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, answer.message_id));
    let accept = format!("{}/{}/accept", SLUG, answer.message_id);

    let body = get_body(&app, &path, Some(&starter)).await;
    assert!(body.contains(&accept));

    let body = get_body(&app, &path, Some(&reader)).await;
    assert!(!body.contains(&accept));
}

#[sqlx::test(migrations = "../../migrations")]
async fn admins_get_admin_view_and_admin_actions(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let reader = UserBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let path = format!("{}?rm=thread", message_path(&forum, thread.message_id));

    let body = get_body(&app, &path, Some(&reader)).await;
    assert!(!body.contains("Administrator-Ansicht"));

    let body = get_body(&app, &path, Some(&admin)).await;
    assert!(body.contains("rel=\"nofollow\">Administrator-Ansicht</a>"));
    assert!(!body.contains("diesen Beitrag löschen"));

    let body = get_body(&app, &format!("{path}&view_all=yes"), Some(&admin)).await;
    assert!(body.contains("Administrator-Ansicht deaktivieren"));
    assert!(body.contains("diesen Beitrag löschen"));
    assert!(body.contains("Thread anpinnen"));
    assert!(body.contains("data-confirm=\"Sind Sie sicher?\""));
}

fn subnav(body: &str) -> &str {
    let start = body.find("class=\"subnav cf-button-nav-list\"").expect("subnav");
    let end = start + body[start..].find("</nav>").expect("end of subnav");

    &body[start..end]
}

#[sqlx::test(migrations = "../../migrations")]
async fn subnav_on_message_page_has_feeds_and_archive(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let app = App::new(pool).await;

    let body = get_body(&app, &message_path(&forum, thread.message_id), None).await;
    let nav = subnav(&body);

    assert!(nav.contains(&format!("/show/feeds/atom/{}\">Atom-Feed</a>", thread.thread_id)));
    assert!(nav.contains(&format!("/show/feeds/rss/{}\">RSS-Feed</a>", thread.thread_id)));
    assert!(nav.contains("/show/archive\">archivierte Beiträge</a>"));
    assert!(!nav.contains("aria-current"));
    assert!(!nav.contains("Verwaltung"));
    assert!(!nav.contains("abonnierte Beiträge"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn subnav_shows_personal_lists_and_admin_links(pool: PgPool) {
    let forum = public_forum(&pool, "show").await;
    let thread = thread(&pool, &forum).await;
    let user = UserBuilder::new().create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool).await;
    let path = message_path(&forum, thread.message_id);

    let body = get_body(&app, &path, Some(&user)).await;
    let nav = subnav(&body);
    assert!(nav.contains("/interesting\">als interessant markierte Beiträge</a>"));
    assert!(nav.contains("/subscriptions\">abonnierte Beiträge</a>"));
    assert!(nav.contains("/invisible\">ausgeblendete Threads</a>"));
    assert!(!nav.contains("Verwaltung"));

    let body = get_body(&app, &path, Some(&admin)).await;
    assert!(subnav(&body).contains("/admin\">Verwaltung</a>"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn messages_of_unreadable_forums_are_not_found(pool: PgPool) {
    let forum = ForumBuilder::new()
        .slug("private")
        .standard_permission(PermissionType::Private)
        .create(&pool)
        .await;
    let thread = thread(&pool, &forum).await;
    let reader = UserBuilder::new().create(&pool).await;
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = message_path(&forum, thread.message_id);

    let response = get(&app, &path, Some(&reader), None).await;
    assert_eq!(StatusCode::NOT_FOUND, response.status());
    assert!(!super::body_text(response).await.contains("Inhalt der Wurzel"));
    assert!(read_ids(&pool, &reader).await.is_empty());

    assert!(get_body(&app, &path, Some(&admin)).await.contains("Inhalt der Wurzel"));
}
