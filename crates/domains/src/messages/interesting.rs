use cf_core::CoreError;
use cf_query_builder::{self as sql, SelectStatement};
use sqlx::PgConnection;

use super::{Message, MessagePage, with_threads, with_user_flags};
use crate::visibility::Visibility;

fn interesting_query(user_id: i64, vis: &Visibility) -> Result<SelectStatement, CoreError> {
    let query = sql::select()
        .from("messages m")
        .inner_join("interesting_messages i", "i.message_id = m.message_id")
        .and_where_with_args("i.user_id = $n", vec![user_id])?
        .and_where_with_args("m.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

    vis.restrict_messages(query, "m")
}

pub async fn interesting_messages(
    user_id: i64,
    vis: &Visibility,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<MessagePage>, CoreError> {
    let total: i64 = interesting_query(user_id, vis)?
        .select("COUNT(*)")
        .into_query_scalar()
        .fetch_one(&mut *db)
        .await?;

    let pages = ((total + per_page - 1) / per_page).max(1);

    if page < 1 || page > pages {
        return Ok(None);
    }

    let messages: Vec<Message> = with_user_flags(interesting_query(user_id, vis)?.select("m.*"), Some(user_id))?
        .order_by("m.created_at DESC")
        .order_by("m.message_id DESC")
        .limit(per_page)
        .offset((page - 1) * per_page)
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    let messages = with_threads(messages, db).await?;

    Ok(Some(MessagePage { messages, total, pages }))
}
