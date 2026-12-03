DROP TRIGGER messages__cache_activity_update_trg ON public.messages;
DROP TRIGGER messages__cache_activity_insert_trg ON public.messages;

CREATE TRIGGER messages__cache_activity_insert_update_trg AFTER INSERT OR UPDATE ON public.messages FOR EACH ROW
  EXECUTE FUNCTION public.cache_user_activity_insert_update_trigger();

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
                             WHERE messages.user_id = OLD.user_id AND created_at >= NOW() - INTERVAL '30 days' AND deleted = false), 0)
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
                             WHERE messages.user_id = NEW.user_id AND created_at >= NOW() - INTERVAL '30 days' AND deleted = false), 0)
    WHERE user_id = NEW.user_id;

  RETURN NEW;
END;
$$;
