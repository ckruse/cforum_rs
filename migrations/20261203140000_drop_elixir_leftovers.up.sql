DROP TABLE oban_jobs;
DROP TABLE oban_beats;
DROP TABLE oban_peers;
DROP TYPE oban_job_state;
DROP FUNCTION oban_jobs_notify();

DROP TABLE twitter_authorizations;

DROP FUNCTION timestamp2local(timestamp without time zone, character varying);
