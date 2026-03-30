DROP TRIGGER messages__thread_set_latest_trigger_update ON public.messages;
DROP TRIGGER messages__thread_set_latest_trigger_delete ON public.messages;

CREATE TRIGGER messages__thread_set_latest_trigger_update AFTER DELETE OR UPDATE ON public.messages FOR EACH ROW EXECUTE FUNCTION public.messages__thread_set_latest_update_delete();
