CREATE FUNCTION public.messages__thread_sync_deleted() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  UPDATE threads
  SET deleted = NEW.deleted
  WHERE message_id = NEW.message_id
    AND deleted IS DISTINCT FROM NEW.deleted;

  RETURN NULL;
END;
$$;

CREATE TRIGGER messages__thread_sync_deleted_insert_trg
  AFTER INSERT ON messages
  FOR EACH ROW EXECUTE FUNCTION public.messages__thread_sync_deleted();

CREATE TRIGGER messages__thread_sync_deleted_update_trg
  AFTER UPDATE OF deleted ON messages
  FOR EACH ROW
  WHEN (OLD.deleted IS DISTINCT FROM NEW.deleted)
  EXECUTE FUNCTION public.messages__thread_sync_deleted();

CREATE FUNCTION public.threads__set_deleted_from_root() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  NEW.deleted := COALESCE((SELECT deleted FROM messages WHERE message_id = NEW.message_id), false);
  RETURN NEW;
END;
$$;

CREATE TRIGGER threads__set_deleted_from_root_trg
  BEFORE INSERT OR UPDATE OF message_id ON threads
  FOR EACH ROW EXECUTE FUNCTION public.threads__set_deleted_from_root();
