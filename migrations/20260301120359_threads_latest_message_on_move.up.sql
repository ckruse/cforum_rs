CREATE OR REPLACE FUNCTION public.messages__thread_set_latest_update_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  UPDATE threads
  SET latest_message = COALESCE(
    (SELECT MAX(created_at) FROM messages WHERE thread_id = threads.thread_id AND deleted = false),
    (SELECT MAX(created_at) FROM messages WHERE thread_id = threads.thread_id),
    '1970-01-01 00:00:00')
  WHERE thread_id = OLD.thread_id;

  IF TG_OP = 'UPDATE' AND NEW.thread_id IS DISTINCT FROM OLD.thread_id THEN
    UPDATE threads
    SET latest_message = COALESCE(
      (SELECT MAX(created_at) FROM messages WHERE thread_id = threads.thread_id AND deleted = false),
      (SELECT MAX(created_at) FROM messages WHERE thread_id = threads.thread_id),
      '1970-01-01 00:00:00')
    WHERE thread_id = NEW.thread_id;
  END IF;

  RETURN NULL;
END;
$$;
