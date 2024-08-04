DROP TABLE remember_tokens;

ALTER TABLE users
  ADD COLUMN authentication_token CHARACTER VARYING(255),
  ADD COLUMN remember_created_at TIMESTAMP WITHOUT TIME ZONE;
