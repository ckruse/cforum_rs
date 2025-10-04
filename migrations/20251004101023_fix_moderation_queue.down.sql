ALTER TABLE moderation_queue
  ALTER COLUMN created_at DROP NOT NULL,
  ALTER COLUMN updated_at DROP NOT NULL,
  ALTER COLUMN closer_id TYPE INT;
