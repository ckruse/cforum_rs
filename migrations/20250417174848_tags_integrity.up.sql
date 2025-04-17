DELETE FROM messages_tags a
USING messages_tags b
WHERE a.message_id = b.message_id
  AND a.tag_id = b.tag_id
  AND a.message_tag_id > b.message_tag_id;

CREATE UNIQUE INDEX messages_tags_message_id_tag_id_idx ON messages_tags (message_id, tag_id);

CREATE OR REPLACE FUNCTION public.count_messages_tag_insert_trigger() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF EXISTS (SELECT 1 FROM messages WHERE message_id = NEW.message_id AND NOT deleted AND NOT draft) THEN
    UPDATE tags SET num_messages = num_messages + 1 WHERE tag_id = NEW.tag_id;
  END IF;

  RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION public.count_messages_tag_delete_trigger() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF EXISTS (SELECT 1 FROM messages WHERE message_id = OLD.message_id AND NOT deleted AND NOT draft) THEN
    UPDATE tags SET num_messages = num_messages - 1 WHERE tag_id = OLD.tag_id;
  END IF;

  RETURN NULL;
END;
$$;

CREATE FUNCTION public.messages__tags_count() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_was_visible BOOLEAN := NOT OLD.deleted AND NOT OLD.draft;
  v_is_visible BOOLEAN := FALSE;
BEGIN
  IF TG_OP = 'UPDATE' THEN
    v_is_visible := NOT NEW.deleted AND NOT NEW.draft;
  END IF;

  IF v_was_visible <> v_is_visible THEN
    UPDATE tags
    SET num_messages = num_messages + CASE WHEN v_is_visible THEN 1 ELSE -1 END
    WHERE tag_id IN (SELECT tag_id FROM messages_tags WHERE message_id = OLD.message_id);
  END IF;

  IF TG_OP = 'DELETE' THEN
    RETURN OLD;
  END IF;

  RETURN NULL;
END;
$$;

CREATE TRIGGER messages__tags_count_update_trg
  AFTER UPDATE OF deleted, draft ON messages
  FOR EACH ROW EXECUTE FUNCTION public.messages__tags_count();

CREATE TRIGGER messages__tags_count_delete_trg
  BEFORE DELETE ON messages
  FOR EACH ROW EXECUTE FUNCTION public.messages__tags_count();

UPDATE tags
SET num_messages = (
  SELECT COUNT(*)
  FROM messages_tags mt
  INNER JOIN messages m USING (message_id)
  WHERE mt.tag_id = tags.tag_id AND NOT m.deleted AND NOT m.draft
);
