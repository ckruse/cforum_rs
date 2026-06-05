use cf_domains::AppState;
use jiff::SignedDuration;
use tower_sessions::ExpiredDeletion;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    cf_domains::init();

    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let state = AppState::new().await?;

    cf_web::assets::check(&state.config)?;

    sqlx::migrate!().run(&state.pool).await?;

    let (caching_store, pg_store) = cf_web::setup_session_stores(&state.pool)?;
    let cleanup = tokio::spawn(async move {
        let result = pg_store
            .continuously_delete_expired(std::time::Duration::from_secs(300))
            .await;

        if let Err(error) = result {
            tracing::error!(?error, "session cleanup stopped");
        }
    });

    let registry = cf_jobs::Registry::new(state.pool.clone(), state.clone())
        .timezone("Europe/Berlin")
        .queue("default", 4)
        .queue("mailers", 2)
        .register::<cf_domains::mail::SendMailJob>()
        .register::<cf_domains::accounts::UserConfirmationMailerJob>()
        .register::<cf_domains::accounts::ResendUserConfirmationMailerJob>()
        .register::<cf_domains::accounts::ResetPasswordMailerJob>()
        .register::<cf_domains::accounts::EmailChangeMailerJob>()
        .register::<cf_domains::accounts::InactivityNotificationMailerJob>()
        .register::<cf_domains::accounts::InactivityNotificationErrorMailerJob>()
        .register::<cf_domains::messages::jobs::NotifyNewThreadJob>()
        .register::<cf_domains::messages::jobs::NotifyNewMessageJob>()
        .register::<cf_domains::messages::jobs::NotifyThreadMovedJob>()
        .register::<cf_domains::messages::jobs::NotifyMentionsJob>()
        .register::<cf_domains::messages::jobs::NotificationMailerJob>()
        .register::<cf_domains::messages::jobs::ModerationMailerJob>()
        .register::<cf_domains::messages::jobs::IndexMessageImagesJob>()
        .register::<cf_domains::priv_messages::PrivMessageMailerJob>()
        .register::<cf_domains::search::IndexMessageJob>()
        .register::<cf_domains::badges::VoteBadgeDistributorJob>()
        .register::<cf_domains::badges::ScoreBadgeDistributorJob>()
        .register::<cf_domains::badges::NewMessageBadgeDistributorJob>()
        .register::<cf_domains::media::ResizeImageJob>()
        .register::<cf_domains::search::ReindexMessagesJob>()
        .register::<cf_domains::cites::IndexCiteJob>()
        .register::<cf_domains::cites::ReindexCitesJob>()
        .register::<cf_domains::cites::NotifyNewCiteJob>()
        .register::<cf_domains::cites::CiteNotificationMailerJob>()
        // System jobs
        .register::<cf_domains::accounts::DeleteUserJob>()
        .register::<cf_domains::forums::DeleteForumJob>()
        .register_cron::<cf_domains::accounts::CleanupUnconfirmedUsersJob>()
        .register_cron::<cf_domains::accounts::CleanTokensJob>()
        .register_cron::<cf_domains::accounts::UserCleanupJob>()
        .register_cron::<cf_domains::accounts::InactivityNotificationJob>()
        .register_cron::<cf_domains::auditing::AuditingCleanupJob>()
        .register_cron::<cf_domains::badges::YearlingBadgeDistributorJob>()
        .register_cron::<cf_domains::threads::ArchiverJob>()
        .register_cron::<cf_domains::cites::CiteArchiverJob>()
        .register_cron::<cf_domains::forums::ForumStatsJob>()
        .register_cron::<cf_domains::page_cache::PageCacheSweeperJob>()
        .register_cron::<cf_domains::media::CleanImagesJob>()
        .register::<cf_domains::maintenance::DatabaseMaintenanceMailerJob>()
        .register_cron::<cf_domains::maintenance::DatabaseMaintenanceJob>();

    let handle = registry.start().await?;

    let listener = tokio::net::TcpListener::bind(state.config.bind).await?;
    tracing::info!("🚀 cforum listening on http://{}", listener.local_addr()?);

    let app = cf_web::routes(state, caching_store);

    let rslt = axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>())
        .with_graceful_shutdown(shutdown())
        .await;

    handle.shutdown(SignedDuration::from_secs(20)).await;
    cleanup.abort();

    rslt?;

    Ok(())
}

async fn shutdown() {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.expect("install Ctrl-C handler");
    };

    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("install SIGTERM handler")
            .recv()
            .await;
    };

    tokio::select! { () = ctrl_c => {}, () = terminate => {} }
}
