DROP INDEX auditing_created_at_idx;

ALTER TABLE auditing ALTER COLUMN user_id TYPE integer;
