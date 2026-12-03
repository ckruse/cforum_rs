CREATE INDEX message_versions_message_id_idx ON message_versions (message_id);
CREATE INDEX scores_vote_id_idx ON scores (vote_id);
CREATE INDEX scores_message_id_idx ON scores (message_id);
CREATE INDEX sessions_expiry_date_idx ON sessions (expiry_date);

CREATE INDEX advent_calendar_days_user_id_idx ON advent_calendar_days (user_id);
CREATE INDEX attendees_user_id_idx ON attendees (user_id);
CREATE INDEX auditing_user_id_idx ON auditing (user_id);
CREATE INDEX cites_user_id_idx ON cites (user_id);
CREATE INDEX cites_creator_user_id_idx ON cites (creator_user_id);
CREATE INDEX cites_votes_user_id_idx ON cites_votes (user_id);
CREATE INDEX interesting_messages_user_id_idx ON interesting_messages (user_id);
CREATE INDEX invisible_threads_user_id_idx ON invisible_threads (user_id);
CREATE INDEX opened_closed_threads_user_id_idx ON opened_closed_threads (user_id);
CREATE INDEX media_owner_id_idx ON media (owner_id);
CREATE INDEX message_versions_user_id_idx ON message_versions (user_id);
CREATE INDEX moderation_queue_closer_id_idx ON moderation_queue (closer_id);
CREATE INDEX subscriptions_user_id_idx ON subscriptions (user_id);
