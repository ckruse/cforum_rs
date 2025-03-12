use cf_core::CoreError;
use cf_domains::AppState;
use cf_domains::messages::Message;
use cf_domains::threads::{Thread, ThreadQuery};

mod notification_mailer_job;
mod notify_new_thread_job;

pub use notification_mailer_job::NotificationMailerJob;
pub use notify_new_thread_job::NotifyNewThreadJob;

async fn load_message(state: &AppState, message_id: i64) -> Result<Option<(Thread, Message)>, CoreError> {
    let forum_ids = state.forums().iter().map(|forum| forum.forum_id).collect();

    let thread = ThreadQuery::new()
        .forums(forum_ids)
        .message_id(message_id)
        .with_messages(true)
        .fetch_optional(&state.pool)
        .await?;

    let Some(mut thread) = thread else {
        return Ok(None);
    };

    let Some(index) = thread
        .messages
        .iter()
        .position(|message| message.message_id == message_id)
    else {
        return Ok(None);
    };

    let message = thread.messages.swap_remove(index);

    Ok(Some((thread, message)))
}
