use cf_core::CoreError;

use super::Site;
use crate::AppState;
use crate::forums::Forum;
use crate::paths::MONTHS;
use crate::tags::Tag;
use crate::threads::Thread;

pub async fn invalidate_thread(
    state: &AppState,
    forum: &Forum,
    thread: &Thread,
    removed_tags: &[Tag],
) -> Result<(), CoreError> {
    let mut tag_slugs = sqlx::query_scalar!(
        r#"
        SELECT DISTINCT t.slug
        FROM tags t
        JOIN messages_tags mt ON mt.tag_id = t.tag_id
        JOIN messages m ON m.message_id = mt.message_id
        WHERE m.thread_id = $1
        "#,
        thread.thread_id
    )
    .fetch_all(&state.pool)
    .await?;

    tag_slugs.extend(removed_tags.iter().map(|tag| tag.slug.clone()));

    let mut paths = vec!["/".to_owned(), "/tags".to_owned()];

    for slug in &tag_slugs {
        paths.push(format!("/tags/{slug}"));
        paths.push(format!("/tags/{slug}/feed.atom"));
    }

    for prefix in [forum.slug.as_str(), "all"] {
        paths.push(format!("/{prefix}"));
        paths.push(format!("/{prefix}/"));
        paths.push(format!("/{prefix}/unanswered"));

        for feed in ["atom", "rss"] {
            paths.push(format!("/{prefix}/feeds/{feed}"));
            paths.push(format!("/{prefix}/feeds/{feed}/{}", thread.thread_id));
        }

        if thread.archived {
            let created_at = thread.created_at.to_jiff();
            let year = created_at.year();
            let month = MONTHS[usize::from(created_at.month().unsigned_abs()) - 1];

            paths.push(format!("/{prefix}/archive"));
            paths.push(format!("/{prefix}/{year}"));
            paths.push(format!("/{prefix}/{year}/{month}"));
        }

        state
            .page_cache
            .invalidate_tree(Site::Forum, &format!("/{prefix}{}", thread.slug))
            .await;
    }

    let paths = paths.iter().map(String::as_str).collect::<Vec<_>>();
    state.page_cache.invalidate(Site::Forum, &paths).await;

    Ok(())
}
