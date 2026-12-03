CREATE OR REPLACE FUNCTION public.cache_user_activity_delete_trigger() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF OLD.user_id IS NULL THEN
    RETURN OLD;
  END IF;

  UPDATE users
    SET activity = COALESCE((SELECT COUNT(*)
                             FROM messages
                             WHERE messages.user_id = OLD.user_id AND created_at >= NOW() - INTERVAL '30 days' AND deleted = false AND draft = false), 0)
    WHERE user_id = OLD.user_id;

  RETURN OLD;
END;
$$;

CREATE OR REPLACE FUNCTION public.cache_user_activity_insert_update_trigger() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF NEW.user_id IS NULL THEN
    RETURN NEW;
  END IF;

  UPDATE users
    SET activity = COALESCE((SELECT COUNT(*)
                             FROM messages
                             WHERE messages.user_id = NEW.user_id AND created_at >= NOW() - INTERVAL '30 days' AND deleted = false AND draft = false), 0)
    WHERE user_id = NEW.user_id;

  RETURN NEW;
END;
$$;

DROP TRIGGER messages__cache_activity_insert_update_trg ON public.messages;

CREATE TRIGGER messages__cache_activity_insert_trg AFTER INSERT ON public.messages FOR EACH ROW
  EXECUTE FUNCTION public.cache_user_activity_insert_update_trigger();

CREATE TRIGGER messages__cache_activity_update_trg AFTER UPDATE OF user_id, deleted, draft, created_at ON public.messages FOR EACH ROW
  WHEN (OLD.user_id IS DISTINCT FROM NEW.user_id OR OLD.deleted IS DISTINCT FROM NEW.deleted
        OR OLD.draft IS DISTINCT FROM NEW.draft OR OLD.created_at IS DISTINCT FROM NEW.created_at)
  EXECUTE FUNCTION public.cache_user_activity_insert_update_trigger();

UPDATE users
  SET activity = COALESCE((SELECT COUNT(*)
                           FROM messages
                           WHERE messages.user_id = users.user_id AND created_at >= NOW() - INTERVAL '30 days' AND deleted = false AND draft = false), 0);
