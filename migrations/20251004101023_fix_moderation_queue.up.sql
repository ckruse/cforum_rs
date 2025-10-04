ALTER TABLE moderation_queue
  ALTER COLUMN created_at SET NOT NULL,
  ALTER COLUMN updated_at SET NOT NULL,
  ALTER COLUMN closer_id TYPE BIGINT;
