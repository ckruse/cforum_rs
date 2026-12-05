DROP FUNCTION gen_forum_stats(bigint);

CREATE FUNCTION gen_forum_stats(p_forum_id integer) RETURNS integer
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_min TIMESTAMP WITHOUT TIME ZONE;
  v_max TIMESTAMP WITHOUT TIME ZONE;
  v_now TIMESTAMP WITHOUT TIME ZONE;
BEGIN
  DELETE FROM forum_stats WHERE forum_id = p_forum_id;

  v_min := (SELECT MIN(DATE_TRUNC('day', created_at)) FROM messages WHERE forum_id = p_forum_id);
  v_max := (SELECT NOW());

  v_now := v_min;
  while v_now < v_max LOOP
    INSERT INTO forum_stats (forum_id, moment, messages, threads)
      VALUES (p_forum_id, v_now,
              (SELECT COUNT(*) FROM messages WHERE forum_id = p_forum_id AND deleted = false AND created_at BETWEEN v_now AND ((v_now + interval '1 day') - interval '1 second')),
              (SELECT COUNT(*) FROM threads WHERE forum_id = p_forum_id AND deleted = false AND created_at BETWEEN v_now AND ((v_now + interval '1 day') - interval '1 second')));
    v_now := v_now + INTERVAL '1 day';
  END LOOP;

  RETURN 0;
END;
$$;

ALTER TABLE forum_stats ALTER COLUMN forum_id TYPE integer;
