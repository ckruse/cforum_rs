use cf_domains::messages::{Flags, MessageFormat};
use jiff::civil::date;
use pretty_assertions::assert_eq;

use super::*;

fn message(deleted: bool, reason: Option<&str>) -> Message {
    let created_at = date(2024, 1, 1).at(12, 0, 0, 0).into();

    Message {
        message_id: 1,
        thread_id: 1,
        forum_id: 1,
        parent_id: None,
        user_id: None,
        mid: None,
        upvotes: 0,
        downvotes: 0,
        draft: false,
        deleted,
        format: MessageFormat::Markdown,
        flags: sqlx::types::Json(Flags {
            reason: reason.map(str::to_owned),
            ..Flags::default()
        }),
        created_at,
        updated_at: created_at,
        author: "Author".to_owned(),
        uuid: None,
        ip: None,
        email: None,
        homepage: None,
        problematic_site: None,
        subject: "Subject".to_owned(),
        content: String::new(),
        editor_id: None,
        edit_author: None,
        thumbnail: None,
        thumbnail_alt: None,
        excerpt: None,
        is_read: false,
        is_subscribed: false,
        is_interesting: false,
        user: None,
        tags: vec![],
    }
}

#[test]
fn render_content_escapes_html() {
    assert_eq!(
        "<pre class=\"legacy-format\">&lt;script&gt;alert(&quot;x&quot;) &amp; &#39;y&#39;&lt;/script&gt;</pre>",
        render_content("<script>alert(\"x\") & 'y'</script>")
    );
}

#[test]
fn web_url_accepts_only_http_urls() {
    assert_eq!(Some("https://example.org/"), web_url(" https://example.org/ "));
    assert_eq!(Some("HTTP://example.org/"), web_url("HTTP://example.org/"));
    assert_eq!(None, web_url("javascript:alert(1)"));
    assert_eq!(None, web_url("example.org"));
    assert_eq!(None, web_url(""));
}

#[test]
fn moderation_text_without_reason_is_none() {
    assert_eq!(None, moderation_text(&message(true, None)));
    assert_eq!(None, moderation_text(&message(true, Some(""))));
}

#[test]
fn moderation_text_localizes_known_reasons() {
    assert_eq!(
        Some("Dieser Beitrag wurde gelöscht: Beitrag ist Spam.".to_owned()),
        moderation_text(&message(true, Some("spam")))
    );
    assert_eq!(
        Some("Dieser Beitrag wurde gesperrt: Beitrag ist rechtlich problematisch.".to_owned()),
        moderation_text(&message(false, Some("illegal")))
    );
}

#[test]
fn moderation_text_keeps_custom_reasons() {
    assert_eq!(
        Some("Dieser Beitrag wurde gelöscht: Doppelpost".to_owned()),
        moderation_text(&message(true, Some("Doppelpost")))
    );
}
