use cf_domains::effects::Effects;
use cf_domains::page_cache::{CacheKey, CachePolicy, PageCache, Site};
use cf_fixtures::{ForumBuilder, MessageBuilder, MessageTagBuilder, TagBuilder, ThreadBuilder};
use jiff::civil::date;
use sqlx::PgPool;

async fn cached(cache: &PageCache, path: &str) -> bool {
    let key = CacheKey::new(Site::Forum, path, "_").unwrap();
    cache.get(&key).await.is_some()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn thread_changes_invalidate_only_affected_pages(db: PgPool) {
    let state = cf_fixtures::app_state(db.clone()).await;
    let forum = ForumBuilder::new().slug("self").create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/23/thread")
        .archived(true)
        .created_at(date(2023, 11, 23).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let css = TagBuilder::new().slug("css").create(&db).await;
    MessageTagBuilder::new().message(&message).tag(&css).create(&db).await;

    let affected = [
        "/",
        "/self/",
        "/all/",
        "/self/2023/nov",
        "/self/2023/nov/23/thread/1",
        "/all/2023/nov/23/thread/1",
        "/tags/css",
    ];
    let unaffected = ["/self/2023/nov/23/other/2", "/tags/html", "/self/2022/dec"];

    for path in affected.iter().chain(&unaffected) {
        let key = CacheKey::new(Site::Forum, path, "_").unwrap();
        state
            .page_cache
            .store(&key, "text/html", b"page".to_vec(), CachePolicy::default(), state.page_cache.generation())
            .await;
    }

    Effects::new().thread_changed(&forum, &thread, &[]).apply(&state).await;

    for path in affected {
        assert!(!cached(&state.page_cache, path).await, "{path} should be invalidated");
    }

    for path in unaffected {
        assert!(cached(&state.page_cache, path).await, "{path} should stay cached");
    }
}
