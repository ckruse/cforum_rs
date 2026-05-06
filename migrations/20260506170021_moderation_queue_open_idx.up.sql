CREATE INDEX moderation_queue_open_idx ON moderation_queue (message_id) WHERE NOT cleared;
