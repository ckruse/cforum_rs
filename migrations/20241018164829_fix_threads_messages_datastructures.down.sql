DROP INDEX interesting_messages_message_id_user_id_idx;

ALTER TABLE invisible_threads ALTER COLUMN user_id TYPE integer;
ALTER TABLE read_messages ALTER COLUMN user_id TYPE integer;

DROP INDEX threads_forum_id_latest_message_active_idx;

ALTER TABLE threads
  ALTER COLUMN flags DROP NOT NULL;

ALTER TABLE messages
  ALTER COLUMN flags DROP NOT NULL;

ALTER TABLE threads DROP CONSTRAINT threads_message_id_fkey;

ALTER TABLE threads
  ADD CONSTRAINT threads_message_id_fkey FOREIGN KEY (message_id)
  REFERENCES messages (message_id) ON UPDATE CASCADE ON DELETE SET NULL;

DROP INDEX messages_thread_id_root_idx;
ALTER TABLE threads ALTER COLUMN message_id DROP NOT NULL;
