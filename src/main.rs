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

use cf_domains::AppState;
use jiff::SignedDuration;
use tower_sessions::ExpiredDeletion;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    cf_domains::init();

    let telemetry = cf_telemetry::init()?;

    let config = cf_core::config::from_env()?;
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(config.max_db_connections)
        .connect(&config.db_url)
        .await?;

    sqlx::migrate!().run(&pool).await?;

    let state = AppState::from_parts(pool, config).await?;

    cf_web::assets::check(&state.config)?;

    state
        .page_cache
        .invalidate_on_release(cf_domains::page_cache::RELEASE)
        .await;

    let (caching_store, pg_store) = cf_web::setup_session_stores(&state.pool)?;
    let cleanup = tokio::spawn(async move {
        let result = pg_store
            .continuously_delete_expired(std::time::Duration::from_secs(300))
            .await;

        if let Err(error) = result {
            tracing::error!(?error, "session cleanup stopped");
        }
    });

    let handle = cf_domains::job_registry::start_jobs(&state).await?;

    let listener = match listenfd::ListenFd::from_env().take_tcp_listener(0)? {
        Some(listener) => {
            listener.set_nonblocking(true)?;
            tokio::net::TcpListener::from_std(listener)?
        }

        None => tokio::net::TcpListener::bind(state.config.bind).await?,
    };

    tracing::info!("🚀 cforum listening on http://{}", listener.local_addr()?);

    let app = cf_web::routes(state, cf_web::DynSessionStore::new(caching_store))?;

    let rslt = axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>())
        .with_graceful_shutdown(shutdown())
        .await;

    handle.shutdown(SignedDuration::from_secs(20)).await;
    cleanup.abort();
    telemetry.shutdown();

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
