DROP TRIGGER threads__set_deleted_from_root_trg ON threads;
DROP FUNCTION public.threads__set_deleted_from_root();

DROP TRIGGER messages__thread_sync_deleted_update_trg ON messages;
DROP TRIGGER messages__thread_sync_deleted_insert_trg ON messages;
DROP FUNCTION public.messages__thread_sync_deleted();
