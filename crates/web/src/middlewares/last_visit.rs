use std::sync::Arc;

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use cf_domains::AppState;
use cf_domains::accounts::{self, LAST_VISIT_UPDATE_INTERVAL, SessionUser};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use moka::ops::compute::Op;

use crate::middlewares::context::Ctx;

pub async fn update(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let user = request
        .extensions()
        .get::<Ctx>()
        .and_then(|ctx| ctx.current_user.as_deref());

    if let Some(user) = user
        && needs_update(user)
    {
        tokio::spawn(reset_user(state, user.user_id));
    }

    next.run(request).await
}

fn needs_update(user: &SessionUser) -> bool {
    let now = Timestamp::now().to_zoned(TimeZone::UTC).datetime();

    user.last_visit
        .is_none_or(|ts| now.duration_since(ts.to_jiff()) >= LAST_VISIT_UPDATE_INTERVAL)
}

async fn reset_user(state: AppState, user_id: i64) {
    let last_visit = match accounts::reset_last_visit(user_id, &state.pool).await {
        Ok(Some(ts)) => ts,
        Ok(None) => return,

        Err(error) => {
            tracing::warn!(?error, user_id, "could not update last_visit");
            return;
        }
    };

    state
        .users
        .entry(user_id)
        .and_compute_with(|entry| async move {
            match entry {
                Some(entry) => {
                    let mut user = Arc::unwrap_or_clone(entry.into_value());
                    user.last_visit = Some(last_visit);
                    Op::Put(Arc::new(user))
                }

                None => Op::Nop,
            }
        })
        .await;
}
