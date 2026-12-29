DELETE FROM remember_tokens WHERE replaced_at IS NOT NULL;

ALTER TABLE remember_tokens
  DROP COLUMN replaced_at;
