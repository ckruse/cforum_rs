CREATE TABLE forum_reviews (
  year SMALLINT PRIMARY KEY,
  version INT NOT NULL,
  data JSONB NOT NULL,
  stale BOOLEAN NOT NULL DEFAULT false,
  computed_at TIMESTAMP WITHOUT TIME ZONE NOT NULL
);

CREATE TABLE user_reviews (
  user_id BIGINT NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
  year SMALLINT NOT NULL,
  scope JSONB NOT NULL,
  version INT NOT NULL,
  data JSONB NOT NULL,
  stale BOOLEAN NOT NULL DEFAULT false,
  computed_at TIMESTAMP WITHOUT TIME ZONE NOT NULL,
  PRIMARY KEY (user_id, year, scope)
);

CREATE INDEX user_reviews_stale_idx ON user_reviews (user_id, year) WHERE stale;

CREATE OR REPLACE FUNCTION public.review_year(ts TIMESTAMP WITHOUT TIME ZONE) RETURNS SMALLINT
    LANGUAGE sql IMMUTABLE
    AS $$
  SELECT EXTRACT(YEAR FROM ts AT TIME ZONE 'UTC' AT TIME ZONE 'Europe/Berlin')::smallint
$$;

CREATE OR REPLACE FUNCTION public.mark_reviews_stale(v_user_id BIGINT, ts TIMESTAMP WITHOUT TIME ZONE) RETURNS void
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF ts IS NULL THEN
    RETURN;
  END IF;

  UPDATE forum_reviews SET stale = true WHERE year = review_year(ts) AND NOT stale;

  IF v_user_id IS NOT NULL THEN
    UPDATE user_reviews SET stale = true WHERE user_id = v_user_id AND year = review_year(ts) AND NOT stale;
  END IF;
END;
$$;

CREATE OR REPLACE FUNCTION public.mark_message_reviews_stale(msg messages) RETURNS void
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_parent_user_id BIGINT;
  v_mentioned BIGINT;
BEGIN
  PERFORM mark_reviews_stale(msg.user_id, msg.created_at);

  IF msg.parent_id IS NOT NULL THEN
    SELECT user_id INTO v_parent_user_id FROM messages WHERE message_id = msg.parent_id;

    IF v_parent_user_id IS NOT NULL THEN
      UPDATE user_reviews SET stale = true WHERE user_id = v_parent_user_id AND year = review_year(msg.created_at) AND NOT stale;
    END IF;
  END IF;

  FOR v_mentioned IN
    SELECT (e->>1)::bigint FROM jsonb_array_elements(COALESCE(msg.flags->'mentions', '[]'::jsonb)) e
  LOOP
    UPDATE user_reviews SET stale = true WHERE user_id = v_mentioned AND year = review_year(msg.created_at) AND NOT stale;
  END LOOP;
END;
$$;

CREATE OR REPLACE FUNCTION public.messages_reviews_stale_trigger() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF TG_OP IN ('UPDATE', 'DELETE') THEN
    PERFORM mark_message_reviews_stale(OLD);
  END IF;

  IF TG_OP IN ('INSERT', 'UPDATE') THEN
    PERFORM mark_message_reviews_stale(NEW);
    RETURN NEW;
  END IF;

  RETURN OLD;
END;
$$;

CREATE TRIGGER messages__reviews_stale_insert_delete_trg AFTER INSERT OR DELETE ON public.messages FOR EACH ROW
  EXECUTE FUNCTION public.messages_reviews_stale_trigger();

CREATE TRIGGER messages__reviews_stale_update_trg
  AFTER UPDATE OF user_id, deleted, draft, forum_id, thread_id, parent_id, created_at, upvotes, downvotes, flags, content, format
  ON public.messages FOR EACH ROW
  WHEN (OLD.user_id IS DISTINCT FROM NEW.user_id OR OLD.deleted IS DISTINCT FROM NEW.deleted
        OR OLD.draft IS DISTINCT FROM NEW.draft OR OLD.forum_id IS DISTINCT FROM NEW.forum_id
        OR OLD.thread_id IS DISTINCT FROM NEW.thread_id OR OLD.parent_id IS DISTINCT FROM NEW.parent_id
        OR OLD.created_at IS DISTINCT FROM NEW.created_at OR OLD.upvotes IS DISTINCT FROM NEW.upvotes
        OR OLD.downvotes IS DISTINCT FROM NEW.downvotes OR OLD.flags IS DISTINCT FROM NEW.flags
        OR OLD.content IS DISTINCT FROM NEW.content OR OLD.format IS DISTINCT FROM NEW.format)
  EXECUTE FUNCTION public.messages_reviews_stale_trigger();

CREATE OR REPLACE FUNCTION public.messages_tags_reviews_stale_trigger() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_message_id BIGINT;
BEGIN
  IF TG_OP = 'DELETE' THEN
    v_message_id := OLD.message_id;
  ELSE
    v_message_id := NEW.message_id;
  END IF;

  PERFORM mark_reviews_stale(m.user_id, m.created_at) FROM messages m WHERE m.message_id = v_message_id;

  RETURN NULL;
END;
$$;

CREATE TRIGGER messages_tags__reviews_stale_trg AFTER INSERT OR DELETE ON public.messages_tags FOR EACH ROW
  EXECUTE FUNCTION public.messages_tags_reviews_stale_trigger();

CREATE OR REPLACE FUNCTION public.scores_reviews_stale_trigger() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_score scores;
BEGIN
  IF TG_OP = 'DELETE' THEN
    v_score := OLD;
  ELSE
    v_score := NEW;
  END IF;

  PERFORM mark_reviews_stale(v_score.user_id, COALESCE(m1.created_at, m2.created_at, v_score.created_at))
     FROM (SELECT 1) one
     LEFT JOIN messages m1 ON m1.message_id = v_score.message_id
     LEFT JOIN votes v ON v.vote_id = v_score.vote_id
     LEFT JOIN messages m2 ON m2.message_id = v.message_id;

  RETURN NULL;
END;
$$;

CREATE TRIGGER scores__reviews_stale_trg AFTER INSERT OR DELETE ON public.scores FOR EACH ROW
  EXECUTE FUNCTION public.scores_reviews_stale_trigger();

CREATE OR REPLACE FUNCTION public.badges_users_reviews_stale_trigger() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF TG_OP IN ('UPDATE', 'DELETE') THEN
    UPDATE user_reviews SET stale = true WHERE user_id = OLD.user_id AND year = review_year(OLD.created_at) AND NOT stale;
  END IF;

  IF TG_OP IN ('INSERT', 'UPDATE') THEN
    UPDATE user_reviews SET stale = true WHERE user_id = NEW.user_id AND year = review_year(NEW.created_at) AND NOT stale;
  END IF;

  RETURN NULL;
END;
$$;

CREATE TRIGGER badges_users__reviews_stale_insert_delete_trg AFTER INSERT OR DELETE ON public.badges_users FOR EACH ROW
  EXECUTE FUNCTION public.badges_users_reviews_stale_trigger();

CREATE TRIGGER badges_users__reviews_stale_update_trg AFTER UPDATE OF active ON public.badges_users FOR EACH ROW
  WHEN (OLD.active IS DISTINCT FROM NEW.active)
  EXECUTE FUNCTION public.badges_users_reviews_stale_trigger();

CREATE OR REPLACE FUNCTION public.users_reviews_stale_trigger() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF TG_OP IN ('UPDATE', 'DELETE') THEN
    UPDATE forum_reviews SET stale = true WHERE year = review_year(OLD.created_at) AND NOT stale;
  END IF;

  IF TG_OP IN ('INSERT', 'UPDATE') THEN
    UPDATE forum_reviews SET stale = true WHERE year = review_year(NEW.created_at) AND NOT stale;
  END IF;

  RETURN NULL;
END;
$$;

CREATE TRIGGER users__reviews_stale_insert_delete_trg AFTER INSERT OR DELETE ON public.users FOR EACH ROW
  EXECUTE FUNCTION public.users_reviews_stale_trigger();

CREATE TRIGGER users__reviews_stale_update_trg AFTER UPDATE OF confirmed_at ON public.users FOR EACH ROW
  WHEN (OLD.confirmed_at IS DISTINCT FROM NEW.confirmed_at)
  EXECUTE FUNCTION public.users_reviews_stale_trigger();
