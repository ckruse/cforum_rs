DROP TRIGGER messages__thread_set_latest_trigger_update ON public.messages;

CREATE TRIGGER messages__thread_set_latest_trigger_delete AFTER DELETE ON public.messages FOR EACH ROW EXECUTE FUNCTION public.messages__thread_set_latest_update_delete();

CREATE TRIGGER messages__thread_set_latest_trigger_update AFTER UPDATE OF thread_id, deleted, created_at ON public.messages FOR EACH ROW
  WHEN (OLD.thread_id IS DISTINCT FROM NEW.thread_id OR OLD.deleted IS DISTINCT FROM NEW.deleted OR OLD.created_at IS DISTINCT FROM NEW.created_at)
  EXECUTE FUNCTION public.messages__thread_set_latest_update_delete();
