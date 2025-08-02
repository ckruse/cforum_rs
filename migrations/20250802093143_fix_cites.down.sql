ALTER TABLE cites
  ALTER COLUMN user_id TYPE INT,
  ALTER COLUMN message_id TYPE INT,
  ALTER COLUMN creator_user_id TYPE INT;

ALTER TABLE cites_votes ALTER COLUMN user_id TYPE INT;
