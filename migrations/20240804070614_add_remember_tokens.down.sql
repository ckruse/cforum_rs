DROP TABLE remember_tokens;

ALTER TABLE users
  ADD COLUMN authentication_token CHARACTER VARYING(255),
  ADD COLUMN remember_created_at TIMESTAMP WITHOUT TIME ZONE;

CREATE UNIQUE INDEX users_authentication_token_idx ON users (authentication_token);
