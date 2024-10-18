UPDATE threads SET flags = '{}' WHERE flags IS NULL;

ALTER TABLE threads
  ALTER COLUMN flags SET NOT NULL;

UPDATE messages SET flags = '{}' WHERE flags IS NULL;

UPDATE messages SET flags = jsonb_set(flags, '{mentions}', (flags->>'mentions')::jsonb)
  WHERE jsonb_typeof(flags->'mentions') = 'string';

ALTER TABLE messages
  ALTER COLUMN flags SET NOT NULL;

UPDATE threads t
SET message_id = r.message_id
FROM messages r
WHERE r.thread_id = t.thread_id
  AND r.parent_id IS NULL
  AND t.message_id IS NULL;

ALTER TABLE threads ALTER COLUMN message_id SET NOT NULL;

CREATE UNIQUE INDEX messages_thread_id_root_idx ON messages (thread_id) WHERE parent_id IS NULL;

ALTER TABLE threads DROP CONSTRAINT threads_message_id_fkey;

ALTER TABLE threads
  ADD CONSTRAINT threads_message_id_fkey FOREIGN KEY (message_id)
  REFERENCES messages (message_id)
  ON UPDATE CASCADE
  DEFERRABLE INITIALLY DEFERRED;

CREATE INDEX threads_forum_id_latest_message_active_idx
  ON threads (forum_id, latest_message DESC, thread_id DESC) WHERE NOT archived;

ALTER TABLE read_messages ALTER COLUMN user_id TYPE bigint;
ALTER TABLE invisible_threads ALTER COLUMN user_id TYPE bigint;

DELETE FROM interesting_messages a
USING interesting_messages b
WHERE a.message_id = b.message_id
  AND a.user_id = b.user_id
  AND a.interesting_message_id > b.interesting_message_id;

CREATE UNIQUE INDEX interesting_messages_message_id_user_id_idx ON interesting_messages (message_id, user_id);
