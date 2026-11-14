ALTER TABLE forums ADD COLUMN host TEXT;
CREATE UNIQUE INDEX forums_host_idx ON forums (lower(host)) WHERE host IS NOT NULL;
