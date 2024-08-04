ALTER TABLE users
  DROP COLUMN authentication_token,
  DROP COLUMN remember_created_at;

CREATE TABLE remember_tokens (
  id BIGSERIAL PRIMARY KEY,
  user_id BIGINT NOT NULL REFERENCES users(user_id) ON DELETE CASCADE ON UPDATE CASCADE,
  token_hash CHARACTER VARYING NOT NULL UNIQUE,
  expires_at TIMESTAMPTZ NOT NULL,
  replaced_at TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX ON remember_tokens(user_id);
