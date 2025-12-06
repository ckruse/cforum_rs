ALTER TABLE votes ADD COLUMN created_at timestamp without time zone;

UPDATE votes v
SET created_at = (SELECT min(s.created_at) FROM scores s WHERE s.vote_id = v.vote_id);
