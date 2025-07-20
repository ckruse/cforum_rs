ALTER TABLE auditing ALTER COLUMN user_id TYPE bigint;

CREATE INDEX auditing_created_at_idx
    ON auditing (created_at);
